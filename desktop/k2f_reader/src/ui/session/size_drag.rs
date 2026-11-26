//! Drag a declared edge. Moves only update the preview. Release writes one undo step.

use super::super::stack::hit_index;
use super::Session;
use k2f_core::{find_in_trees, GeometryNode, GridTrack, NodeContent, Pt};
use k2f_edit::{
    box_size_after_drag, column_of_cell, track_after_drag, BoxEdge, BoxSize, EditError,
};

/// Grab band is a quarter of the side, and never more than 8pt, so a checkbox
/// center still focuses the field.
const OUTSIDE_MILLI: i128 = 2_000;

#[derive(Clone)]
pub(super) struct SizeDrag {
    page: usize,
    x: f64,
    y: f64,
    kind: DragTarget,
}

#[derive(Clone)]
enum DragTarget {
    Box {
        image: bool,
        id: String,
        edge: BoxEdge,
        start: BoxSize,
    },
    Column {
        id: String,
        index: usize,
        start: GridTrack,
    },
}

enum Pending {
    Image {
        id: String,
        width: Pt,
        height: Pt,
    },
    Form {
        id: String,
        width: Pt,
        height: Pt,
    },
    Column {
        id: String,
        index: usize,
        track: GridTrack,
    },
}

impl Session {
    /// A window point on the right edge of `id`, clear of the bottom band.
    pub fn box_edge_point(&mut self, id: &str) -> Option<(f64, f64)> {
        let (page, x_pt, y_pt) = {
            let body = self.body.as_ref()?;
            let geometry = &body.shown_layout().geometry;
            let (page, node) =
                geometry.pages.iter().enumerate().find_map(|(page, pg)| {
                    find_geo(&pg.root, id).map(|node| (page, node.clone()))
                })?;
            let inset = edge_band(node.width.0).min(3_000).max(1_000);
            let bottom = edge_band(node.height.0);
            let y = if node.height.0 > bottom * 2 {
                node.y.0 + (node.height.0 - bottom) / 2
            } else {
                node.y.0 + node.height.0 / 2
            };
            let x = node.x.0 + node.width.0 - inset;
            (page, x as f64 / 1000.0, y as f64 / 1000.0)
        };
        self.jump_to_page(page);
        let view = self.view_at(page, self.win_w, self.win_h);
        Some(view.pt_to_window(x_pt, y_pt))
    }

    pub(super) fn begin_size_drag(&mut self, x: f64, y: f64) -> bool {
        // A click that is not on an edge must leave an in-progress composition
        // alone. Only a real handle cancels it, then the hit is taken again
        // on State A so the drag does not follow the preview boxes.
        if self.edge_hit(x, y).is_none() {
            return false;
        }
        if let Some(body) = self.body.as_mut() {
            body.cancel_preedit();
            body.clear_size_preview();
        }
        let Some((page, kind)) = self.edge_hit(x, y) else {
            return false;
        };
        self.clear_body_caret();
        self.sel_from = None;
        self.sel_to = None;
        self.selection_page = None;
        self.edit.clear_error();
        self.size_drag = Some(SizeDrag { page, x, y, kind });
        true
    }

    pub(super) fn move_size_drag(&mut self, x: f64, y: f64) {
        let Some(drag) = self.size_drag.clone() else {
            return;
        };
        let (dx, dy) = self.drag_delta(&drag, x, y);
        match propose(&drag, dx, dy) {
            Ok(change) => self.preview_change(change),
            Err(msg) => self.reject_size_move(msg),
        }
    }

    /// Commit the drag. `false` means the pointer was not resizing.
    pub(super) fn finish_size_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(drag) = self.size_drag.take() else {
            return false;
        };
        let (dx, dy) = self.drag_delta(&drag, x, y);
        let result = match propose(&drag, dx, dy) {
            Ok(change) => self.commit_change(change),
            Err(msg) => Err(msg),
        };
        if let Err(msg) = result {
            if let Some(body) = self.body.as_mut() {
                body.clear_size_preview();
            }
            self.edit.set_error(msg);
        } else {
            self.edit.clear_error();
        }
        self.sync_body(false);
        true
    }

    pub(super) fn clear_size_drag(&mut self) {
        self.size_drag = None;
        if let Some(body) = self.body.as_mut() {
            body.clear_size_preview();
        }
    }

    pub(super) fn size_cursor(&self, x: f64, y: f64) -> Option<super::PointerCursor> {
        if let Some(drag) = &self.size_drag {
            return Some(drag_cursor(drag));
        }
        if !self.is_editing() || self.popover_open() {
            return None;
        }
        self.edge_hit(x, y).map(|(_, kind)| drag_cursor_kind(&kind))
    }

    fn preview_change(&mut self, change: Pending) {
        let applied = self.body.as_mut().map(|body| match &change {
            Pending::Image { id, width, height } => body.preview_image_size(id, *width, *height),
            Pending::Form { id, width, height } => body.preview_form_size(id, *width, *height),
            Pending::Column { id, index, track } => body.preview_column_track(id, *index, *track),
        });
        match applied {
            Some(Ok(())) => {
                self.edit.clear_error();
                self.sync_body(false);
            }
            Some(Err(err)) => self.reject_size_move(err.to_string()),
            None => self.edit.set_error("Not editing.".into()),
        }
    }

    /// The move was refused. Drop the last sample and say why.
    fn reject_size_move(&mut self, msg: String) {
        if let Some(body) = self.body.as_mut() {
            body.clear_size_preview();
        }
        self.edit.set_error(msg);
        self.sync_body(false);
    }

    fn commit_change(&mut self, change: Pending) -> Result<(), String> {
        let body = self
            .body
            .as_mut()
            .ok_or_else(|| "Not editing.".to_string())?;
        let result = match change {
            Pending::Image { id, width, height } => body.set_image_size(&id, width, height),
            Pending::Form { id, width, height } => body.set_form_size(&id, width, height),
            Pending::Column { id, index, track } => body.set_column_track(&id, index, track),
        };
        result.map_err(|err: EditError| err.to_string())
    }

    fn drag_delta(&self, drag: &SizeDrag, x: f64, y: f64) -> (i64, i64) {
        let view = self.view_at(drag.page, self.win_w, self.win_h);
        let (x0, y0) = view.window_to_pt(drag.x, drag.y);
        let (x1, y1) = view.window_to_pt(x, y);
        (
            super::milli_pt(x1) - super::milli_pt(x0),
            super::milli_pt(y1) - super::milli_pt(y0),
        )
    }

    fn edge_hit(&self, x: f64, y: f64) -> Option<(usize, DragTarget)> {
        if !self.is_editing() {
            return None;
        }
        let body = self.body.as_ref()?;
        let views = self.all_views(self.win_w, self.win_h);
        let page = hit_index(x, y, &views)?;
        let (px, py) = views[page].window_to_pt(x, y);
        let at_x = i128::from(super::milli_pt(px));
        let at_y = i128::from(super::milli_pt(py));
        let page_root = &body.shown_layout().geometry.pages.get(page)?.root;
        let root = &body.package().root;
        let running = &body.package().manifest.running_blocks;
        let mut best: Option<(i128, DragTarget)> = None;
        walk_geo(page_root, &mut |node| {
            let Some(target) = target_at(node, root, running, at_x, at_y) else {
                return;
            };
            let area = node.width.0.saturating_mul(node.height.0);
            let replace = best.as_ref().map(|(have, _)| area <= *have).unwrap_or(true);
            if replace {
                best = Some((area, target));
            }
        });
        best.map(|(_, kind)| (page, kind))
    }
}

fn propose(drag: &SizeDrag, dx: i64, dy: i64) -> Result<Pending, String> {
    match &drag.kind {
        DragTarget::Box {
            image,
            id,
            edge,
            start,
        } => {
            let next = box_size_after_drag(*start, *edge, dx, dy);
            if *image {
                Ok(Pending::Image {
                    id: id.clone(),
                    width: next.width,
                    height: next.height,
                })
            } else {
                Ok(Pending::Form {
                    id: id.clone(),
                    width: next.width,
                    height: next.height,
                })
            }
        }
        DragTarget::Column { id, index, start } => {
            let track = track_after_drag(*start, dx).map_err(str::to_string)?;
            Ok(Pending::Column {
                id: id.clone(),
                index: *index,
                track,
            })
        }
    }
}

fn target_at(
    geo: &GeometryNode,
    root: &k2f_core::SemanticNode,
    running: &[k2f_core::RunningBlockNode],
    x: i128,
    y: i128,
) -> Option<DragTarget> {
    let node = find_in_trees(root, running, &geo.id)?;
    match &node.content {
        NodeContent::Image { width, height, .. } => {
            let edge = box_edge(geo, x, y)?;
            Some(DragTarget::Box {
                image: true,
                id: geo.id.clone(),
                edge,
                start: BoxSize {
                    width: *width,
                    height: *height,
                },
            })
        }
        NodeContent::FormField(spec) => {
            let edge = box_edge(geo, x, y)?;
            Some(DragTarget::Box {
                image: false,
                id: geo.id.clone(),
                edge,
                start: BoxSize {
                    width: spec.width.unwrap_or(geo.width),
                    height: spec.height.unwrap_or(geo.height),
                },
            })
        }
        _ => {
            if !on_right(geo, x, y) {
                return None;
            }
            let col = column_of_cell(root, running, &geo.id)?;
            Some(DragTarget::Column {
                id: col.table_id,
                index: col.index,
                start: col.track,
            })
        }
    }
}

fn box_edge(node: &GeometryNode, x: i128, y: i128) -> Option<BoxEdge> {
    match (on_right(node, x, y), on_bottom(node, x, y)) {
        (true, true) => Some(BoxEdge::Corner),
        (true, false) => Some(BoxEdge::Right),
        (false, true) => Some(BoxEdge::Bottom),
        (false, false) => None,
    }
}

fn on_right(node: &GeometryNode, x: i128, y: i128) -> bool {
    let right = node.x.0 + node.width.0;
    let band = edge_band(node.width.0);
    x >= right - band && x <= right + OUTSIDE_MILLI && y >= node.y.0 && y < node.y.0 + node.height.0
}

fn on_bottom(node: &GeometryNode, x: i128, y: i128) -> bool {
    let bottom = node.y.0 + node.height.0;
    let band = edge_band(node.height.0);
    y >= bottom - band
        && y <= bottom + OUTSIDE_MILLI
        && x >= node.x.0
        && x < node.x.0 + node.width.0
}

fn edge_band(span: i128) -> i128 {
    (span / 4).clamp(2_000, 8_000)
}

fn drag_cursor(drag: &SizeDrag) -> super::PointerCursor {
    drag_cursor_kind(&drag.kind)
}

fn drag_cursor_kind(kind: &DragTarget) -> super::PointerCursor {
    match kind {
        DragTarget::Column { .. } => super::PointerCursor::EwResize,
        DragTarget::Box { edge, .. } => match edge {
            BoxEdge::Right => super::PointerCursor::EwResize,
            BoxEdge::Bottom => super::PointerCursor::NsResize,
            BoxEdge::Corner => super::PointerCursor::NwseResize,
        },
    }
}

fn find_geo<'a>(node: &'a GeometryNode, id: &str) -> Option<&'a GeometryNode> {
    if node.id == id {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_geo(child, id))
}

fn walk_geo(node: &GeometryNode, visit: &mut impl FnMut(&GeometryNode)) {
    visit(node);
    for child in &node.children {
        walk_geo(child, visit);
    }
}
