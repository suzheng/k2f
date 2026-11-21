//! Write an image, a form box, or one table column.
//!
//! The numbers are the declared fields that already exist. A preview lays out
//! a copy and does not push undo. The matching `set_*` call records one step.

use k2f_core::{
    find_in_trees, find_in_trees_mut, GridTrack, Manifest, NodeContent, Pt, RunningBlockNode,
    SemanticNode,
};
use k2f_layout::prepare_manifest_for_layout;

use crate::error::EditError;
use crate::invalidate::{dirty_range, DirtyRange, EditTxn};

use super::{assets_arg, layout_of, validate_manifest, EditSession};

impl EditSession {
    /// Declared image size. Both axes are stored as given. The image file is not read.
    pub fn set_image_size(&mut self, id: &str, width: Pt, height: Pt) -> Result<(), EditError> {
        self.commit_box(id, width, height, true)
    }

    /// Declared form box. The value and `lines` stay put, and layout runs.
    /// A form value still uses [`EditTxn::Form`] and does not.
    pub fn set_form_size(&mut self, id: &str, width: Pt, height: Pt) -> Result<(), EditError> {
        self.commit_box(id, width, height, false)
    }

    /// Replace one column with `track`. `auto` is rejected. `pt` stays `pt` and `fr` stays `fr`.
    pub fn set_column_track(
        &mut self,
        id: &str,
        index: usize,
        track: GridTrack,
    ) -> Result<(), EditError> {
        self.drop_composition();
        if self.track_unchanged(id, index, track)? {
            return Ok(());
        }
        let snap = self.snap_tree();
        let caret = self.caret.clone();
        apply_track(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            id,
            index,
            track,
        )?;
        self.record_tree(
            snap,
            caret,
            &[EditTxn::Tracks {
                node_id: id.to_string(),
            }],
        )
    }

    pub fn preview_image_size(&mut self, id: &str, width: Pt, height: Pt) -> Result<(), EditError> {
        self.preview_box(id, width, height, true)
    }

    pub fn preview_form_size(&mut self, id: &str, width: Pt, height: Pt) -> Result<(), EditError> {
        self.preview_box(id, width, height, false)
    }

    pub fn preview_column_track(
        &mut self,
        id: &str,
        index: usize,
        track: GridTrack,
    ) -> Result<(), EditError> {
        let prepared = (|| {
            if self.track_unchanged(id, index, track)? {
                return Ok(None);
            }
            let mut manifest = self.engine_manifest();
            apply_track(
                &mut manifest.root,
                &mut manifest.running_blocks,
                id,
                index,
                track,
            )?;
            Ok(Some(manifest))
        })();
        self.finish_preview(
            prepared,
            EditTxn::Tracks {
                node_id: id.to_string(),
            },
        )
    }

    /// Drop a size preview. State A is whatever the last `set_*` wrote.
    pub fn clear_size_preview(&mut self) {
        self.preview = None;
    }

    fn commit_box(
        &mut self,
        id: &str,
        width: Pt,
        height: Pt,
        image: bool,
    ) -> Result<(), EditError> {
        self.drop_composition();
        require_milli(id, width, height)?;
        if box_unchanged(self.trees(), id, width, height, image)? {
            return Ok(());
        }
        let snap = self.snap_tree();
        let caret = self.caret.clone();
        apply_box(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            id,
            width,
            height,
            image,
        )?;
        self.record_tree(
            snap,
            caret,
            &[EditTxn::Flow {
                node_id: id.to_string(),
            }],
        )
    }

    fn preview_box(
        &mut self,
        id: &str,
        width: Pt,
        height: Pt,
        image: bool,
    ) -> Result<(), EditError> {
        let prepared = (|| {
            require_milli(id, width, height)?;
            if box_unchanged(self.trees(), id, width, height, image)? {
                return Ok(None);
            }
            let mut manifest = self.engine_manifest();
            apply_box(
                &mut manifest.root,
                &mut manifest.running_blocks,
                id,
                width,
                height,
                image,
            )?;
            Ok(Some(manifest))
        })();
        self.finish_preview(
            prepared,
            EditTxn::Flow {
                node_id: id.to_string(),
            },
        )
    }

    /// `None` means the declared size did not change, so the preview is dropped.
    /// A rejection also drops it: the previous sample must not stay on screen.
    fn finish_preview(
        &mut self,
        prepared: Result<Option<Manifest>, EditError>,
        txn: EditTxn,
    ) -> Result<(), EditError> {
        let manifest = match prepared {
            Ok(Some(manifest)) => manifest,
            Ok(None) => {
                self.preview = None;
                return Ok(());
            }
            Err(err) => {
                self.preview = None;
                return Err(err);
            }
        };
        if let Err(err) = self.show_preview(manifest, &txn) {
            self.preview = None;
            return Err(err);
        }
        Ok(())
    }

    fn track_unchanged(&self, id: &str, index: usize, track: GridTrack) -> Result<bool, EditError> {
        let old = read_track(self.trees(), id, index)?;
        accept_track(old, track, id, index)?;
        Ok(old == track)
    }

    fn trees(&self) -> (&SemanticNode, &[RunningBlockNode]) {
        (&self.package.root, &self.package.manifest.running_blocks)
    }

    fn show_preview(&mut self, manifest: Manifest, txn: &EditTxn) -> Result<(), EditError> {
        let ids = match dirty_range(&manifest.root, txn) {
            DirtyRange::Nodes(ids) => ids,
            DirtyRange::Skip => {
                return Err(EditError::Rejected(
                    "A size change has to reflow the following boxes.".into(),
                ));
            }
        };
        let prepared = prepare_manifest_for_layout(manifest, assets_arg(&self.assets))
            .map_err(EditError::Layout)?;
        validate_manifest(&prepared, &self.vocab)?;
        let layout = layout_of(
            &self.font_lib,
            &self.theme,
            &prepared,
            &self.memory,
            Some(&ids),
            false,
        )?;
        self.preedit.clear();
        self.preview = Some(layout);
        Ok(())
    }
}

fn require_milli(id: &str, width: Pt, height: Pt) -> Result<(), EditError> {
    let fits = |n: i128| n > 0 && n <= i64::MAX as i128;
    if fits(width.0) && fits(height.0) {
        Ok(())
    } else {
        Err(EditError::Rejected(format!(
            "'{id}' width and height must be positive millipoints."
        )))
    }
}

fn box_unchanged(
    trees: (&SemanticNode, &[RunningBlockNode]),
    id: &str,
    width: Pt,
    height: Pt,
    image: bool,
) -> Result<bool, EditError> {
    let node = find_node(trees, id)?;
    match &node.content {
        NodeContent::Image {
            width: have_w,
            height: have_h,
            ..
        } if image => Ok(*have_w == width && *have_h == height),
        NodeContent::FormField(spec) if !image => {
            Ok(spec.width == Some(width) && spec.height == Some(height))
        }
        NodeContent::Image { .. } => Err(EditError::Rejected(format!(
            "'{id}' is an image. Its size is width and height, not a form box."
        ))),
        NodeContent::FormField(_) => Err(EditError::Rejected(format!(
            "'{id}' is a form field. Its box size is not an image size."
        ))),
        _ => Err(EditError::Rejected(format!(
            "'{id}' has no declared width and height."
        ))),
    }
}

fn apply_box(
    root: &mut SemanticNode,
    running: &mut [RunningBlockNode],
    id: &str,
    width: Pt,
    height: Pt,
    image: bool,
) -> Result<(), EditError> {
    let node = find_in_trees_mut(root, running, id)
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))?;
    match &mut node.content {
        NodeContent::Image {
            width: slot_w,
            height: slot_h,
            ..
        } if image => {
            *slot_w = width;
            *slot_h = height;
            Ok(())
        }
        NodeContent::FormField(spec) if !image => {
            spec.width = Some(width);
            spec.height = Some(height);
            Ok(())
        }
        _ => Err(EditError::Rejected(format!(
            "'{id}' has no declared width and height."
        ))),
    }
}

fn read_track(
    trees: (&SemanticNode, &[RunningBlockNode]),
    id: &str,
    index: usize,
) -> Result<GridTrack, EditError> {
    let node = find_node(trees, id)?;
    let NodeContent::Table(spec) = &node.content else {
        return Err(EditError::Rejected(format!(
            "'{id}' is not a table. Column width is a track on the table."
        )));
    };
    spec.column_widths
        .get(index)
        .copied()
        .ok_or_else(|| EditError::Rejected(format!("Table '{id}' has no column {index}.")))
}

fn accept_track(old: GridTrack, new: GridTrack, id: &str, index: usize) -> Result<(), EditError> {
    if matches!(new, GridTrack::Auto { .. }) || matches!(old, GridTrack::Auto { .. }) {
        return Err(EditError::Rejected(format!(
            "Table '{id}' column {index} does not accept auto. Use pt or fr."
        )));
    }
    let same_unit = matches!(
        (old, new),
        (GridTrack::Pt { .. }, GridTrack::Pt { .. }) | (GridTrack::Fr { .. }, GridTrack::Fr { .. })
    );
    if !same_unit {
        return Err(EditError::Rejected(format!(
            "Column {index} of '{id}' is {}. This drag stays that unit and does not become {}.",
            unit(old),
            unit(new)
        )));
    }
    match new {
        GridTrack::Pt { pt } if pt <= 0 => Err(EditError::Rejected(format!(
            "Table '{id}' column {index} must stay a positive pt."
        ))),
        GridTrack::Fr { fr } if fr <= 0 => Err(EditError::Rejected(format!(
            "Table '{id}' column {index} must stay a positive fr."
        ))),
        _ => Ok(()),
    }
}

fn apply_track(
    root: &mut SemanticNode,
    running: &mut [RunningBlockNode],
    id: &str,
    index: usize,
    track: GridTrack,
) -> Result<(), EditError> {
    let old = read_track((&*root, &*running), id, index)?;
    accept_track(old, track, id, index)?;
    let node = find_in_trees_mut(root, running, id)
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))?;
    let NodeContent::Table(spec) = &mut node.content else {
        return Err(EditError::Rejected(format!(
            "'{id}' is not a table. Column width is a track on the table."
        )));
    };
    spec.column_widths[index] = track;
    Ok(())
}

fn find_node<'a>(
    trees: (&'a SemanticNode, &'a [RunningBlockNode]),
    id: &str,
) -> Result<&'a SemanticNode, EditError> {
    find_in_trees(trees.0, trees.1, id)
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))
}

fn unit(track: GridTrack) -> &'static str {
    match track {
        GridTrack::Pt { .. } => "pt",
        GridTrack::Fr { .. } => "fr",
        GridTrack::Auto { .. } => "auto",
    }
}
