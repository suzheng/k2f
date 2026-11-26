use k2f_core::{
    byte_at_char, delete_text_bytes, delete_text_bytes_raw, find_in_trees, find_in_trees_mut,
    insert_text_bytes, insert_text_bytes_raw, is_font_face_path, node_text, normalize_manifest_nfc,
    validate_manifest_node_ids, validate_manifest_running_blocks, validate_semantic_tree,
    validate_semantic_tree_with_theme_vocab, AssetsMap, BytePos, Manifest, Modifier, NodeContent,
    TextPos, ThemeVocab,
};
use k2f_layout::{
    layout_with_memory, load_font_library, prepare_manifest_for_layout, validate_theme_fonts,
    LayoutMemory, SessionLayout, Theme,
};
use k2f_package::Package;
use k2f_text::FontLibrary;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::error::{validation, EditError};
use crate::txn::{History, NodeSnap, TreeRev, TreeSnap};
use crate::Caret;

mod clip;
mod format;
mod idle;
mod insert;
mod mark;
mod math;
mod merge;
mod mods;
mod reorder;
mod size;
mod split;
mod structure;
mod style;
mod tree;
mod type_cmd;

use crate::invalidate::{dirty_range, DirtyRange, EditTxn};

pub use clip::Span;
pub use mark::{CaretMark, GlyphBox};
pub use reorder::{SiblingStep, NO_NODE_POSITION};

/// Edit session over an expanded [`Package`].
///
/// Fonts and the theme are parsed once. A committed edit asks
/// [`dirty_range`] which nodes to rebuild, then continues pagination from
/// that keep group. Undo stores the text transaction, not pixels.
pub struct EditSession {
    package: Package,
    /// Table id → asset path. The live root stays expanded; publish collapses a clone.
    table_assets: BTreeMap<String, String>,
    theme: Theme,
    vocab: ThemeVocab,
    font_lib: FontLibrary,
    assets: AssetsMap,
    memory: LayoutMemory,
    layout: SessionLayout,
    /// Snapshot after open, so a caret move is not a dirty document.
    base_root: k2f_core::SemanticNode,
    base_running: Vec<k2f_core::RunningBlockNode>,
    caret: Option<Caret>,
    /// Shift-selection anchor. `None` means the caret is a collapsed point.
    /// A different node is allowed when both are in one run of text siblings.
    anchor: Option<Caret>,
    /// IME composition. Not part of State A.
    preedit: String,
    preview: Option<SessionLayout>,
    relayouts: u64,
    /// `prepared_manifest` inside the last validation, then the one inside relayout.
    prepare_validate: Duration,
    prepare_relayout: Duration,
    /// `layout_with_memory` in the last relayout. Manifest preparation is excluded.
    layout_time: Duration,
    undo: Vec<History>,
    redo: Vec<History>,
    /// Last Copy. Paste reads this. Not part of State A.
    clipboard: Option<clip::PasteClip>,
    /// Set when idle diff replaced the cached geometry with `compile_outcome`.
    engine_fault: Option<String>,
}

impl EditSession {
    pub fn open(mut package: Package) -> Result<Self, EditError> {
        if !package.fonts.keys().any(|path| is_font_face_path(path)) {
            return Err(EditError::Layout(
                "FONT_MISSING: package has no embedded fonts under assets/fonts/".into(),
            ));
        }
        let theme_value: Value = serde_json::from_str(&package.theme_json)
            .map_err(|e| EditError::Validation(format!("Theme JSON error: {e}")))?;
        let theme: Theme = serde_json::from_value(theme_value.clone())
            .map_err(|e| EditError::Validation(format!("Theme JSON error: {e}")))?;
        let vocab: ThemeVocab = serde_json::from_value(theme_value)
            .map_err(|e| EditError::Validation(format!("Theme JSON error: {e}")))?;

        let table_assets = package
            .expand_table_assets()
            .map_err(|err| EditError::Package(err.to_string()))?;

        let mut manifest = package.engine_manifest();
        normalize_manifest_nfc(&mut manifest);
        package.root = manifest.root;
        package.manifest.running_blocks = manifest.running_blocks;

        let assets = package
            .assets
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<AssetsMap>();
        let prepared = prepare_manifest_for_layout(package.engine_manifest(), assets_arg(&assets))
            .map_err(EditError::Layout)?;
        validate_manifest(&prepared, &vocab)?;

        let font_lib = load_font_library(&package.fonts).map_err(EditError::Layout)?;
        validate_theme_fonts(&theme, &font_lib).map_err(EditError::Layout)?;
        let memory = LayoutMemory::new();
        let layout = layout_of(&font_lib, &theme, &prepared, &memory, None, true)?;
        let base_root = package.root.clone();
        let base_running = package.manifest.running_blocks.clone();
        Ok(Self {
            package,
            table_assets,
            theme,
            vocab,
            font_lib,
            assets,
            memory,
            layout,
            base_root,
            base_running,
            caret: None,
            anchor: None,
            preedit: String::new(),
            preview: None,
            relayouts: 0,
            prepare_validate: Duration::ZERO,
            prepare_relayout: Duration::ZERO,
            layout_time: Duration::ZERO,
            undo: Vec::new(),
            redo: Vec::new(),
            clipboard: None,
            engine_fault: None,
        })
    }

    pub fn package(&self) -> &Package {
        &self.package
    }

    /// Asset path recorded when this table was expanded, if it was an asset table.
    pub fn table_asset_path(&self, id: &str) -> Option<&str> {
        self.table_assets.get(id).map(String::as_str)
    }

    pub fn geometry(&self) -> &k2f_core::LayoutResult {
        &self.layout.geometry
    }

    pub fn render_plan(&self) -> &k2f_core::RenderPlan {
        &self.layout.render_plan
    }

    pub fn caret(&self) -> Option<&Caret> {
        self.caret.as_ref()
    }

    pub fn node_text(&self, id: &str) -> Option<&str> {
        find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .and_then(node_text)
    }

    pub fn theme_json(&self) -> &str {
        &self.package.theme_json
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.vocab.roles.contains_key(role)
    }

    pub fn fonts(&self) -> &std::collections::BTreeMap<String, Vec<u8>> {
        &self.package.fonts
    }

    pub fn engine_manifest(&self) -> Manifest {
        self.package.engine_manifest()
    }

    /// Re-paginate the whole tree. Text measurements stay cached.
    pub fn relayout(&mut self) -> Result<(), EditError> {
        self.relayout_ids(None)
    }

    fn apply_txn(&mut self, txn: &EditTxn) -> Result<(), EditError> {
        self.apply_txns(std::slice::from_ref(txn))
    }

    pub(crate) fn apply_txns(&mut self, txns: &[EditTxn]) -> Result<(), EditError> {
        let mut ids = Vec::new();
        for txn in txns {
            if let DirtyRange::Nodes(more) = dirty_range(&self.package.root, txn) {
                for id in more {
                    if !ids.iter().any(|have| have == &id) {
                        ids.push(id);
                    }
                }
            }
        }
        if ids.is_empty() {
            return Ok(());
        }
        self.relayout_ids(Some(&ids))
    }

    fn relayout_ids(&mut self, dirty: Option<&[String]>) -> Result<(), EditError> {
        self.relayouts += 1;
        let started = Instant::now();
        let prepared = self.prepared_manifest()?;
        self.prepare_relayout = started.elapsed();
        validate_manifest(&prepared, &self.vocab)?;
        let started = Instant::now();
        self.layout = layout_of(
            &self.font_lib,
            &self.theme,
            &prepared,
            &self.memory,
            dirty,
            true,
        )?;
        self.layout_time = started.elapsed();
        Ok(())
    }

    pub fn insert_bytes(
        &mut self,
        node_id: &str,
        at: BytePos,
        text: &str,
    ) -> Result<Caret, EditError> {
        if text.is_empty() {
            let pos = insert_text_bytes(
                &mut self.package.root,
                &mut self.package.manifest.running_blocks,
                node_id,
                at,
                text,
            )?;
            return Ok(self.place(node_id, pos));
        }
        let before = self.snap(node_id)?;
        let caret_before = self.caret.clone();
        let pos = insert_text_bytes(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            node_id,
            at,
            text,
        );
        self.finish(node_id, before, caret_before, pos)
    }

    pub fn delete_bytes(
        &mut self,
        node_id: &str,
        start: BytePos,
        end: BytePos,
    ) -> Result<Caret, EditError> {
        if start == end {
            let pos = delete_text_bytes(
                &mut self.package.root,
                &mut self.package.manifest.running_blocks,
                node_id,
                start,
                end,
            )?;
            return Ok(self.place(node_id, pos));
        }
        let before = self.snap(node_id)?;
        let caret_before = self.caret.clone();
        let pos = delete_text_bytes(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            node_id,
            start,
            end,
        );
        self.finish(node_id, before, caret_before, pos)
    }

    /// Layout `preedit` as if it were inserted at `caret`. The package is not modified.
    pub fn preview_preedit(
        &self,
        caret: &Caret,
        preedit: &str,
    ) -> Result<SessionLayout, EditError> {
        self.reject_math_typing(&caret.node_id)?;
        let body = self.edited_text(&caret.node_id).ok_or_else(|| {
            EditError::Node(k2f_core::NodeEditError::UnknownId(caret.node_id.clone()))
        })?;
        let (start, end) = self.preedit_span(caret);
        let at = byte_at_char(&body, start).ok_or_else(|| {
            EditError::Validation(format!("char index {start} is outside '{}'", caret.node_id))
        })?;
        let end_at = byte_at_char(&body, end).ok_or_else(|| {
            EditError::Validation(format!("char index {end} is outside '{}'", caret.node_id))
        })?;
        // NFC the asset-expanded copy first, then splice. A selection is
        // removed on the copy so the preview matches commit. The pre-edit
        // string stays in the caller's form; commit is what normalizes.
        let mut prepared = self.prepared_manifest()?;
        if at != end_at {
            delete_text_bytes_raw(
                &mut prepared.root,
                &mut prepared.running_blocks,
                &caret.node_id,
                at,
                end_at,
            )?;
        }
        if !preedit.is_empty() {
            insert_text_bytes_raw(
                &mut prepared.root,
                &mut prepared.running_blocks,
                &caret.node_id,
                at,
                preedit,
            )?;
        }
        let dirty = match dirty_range(
            &prepared.root,
            &EditTxn::Text {
                node_id: caret.node_id.clone(),
            },
        ) {
            DirtyRange::Nodes(ids) => ids,
            DirtyRange::Skip => vec![caret.node_id.clone()],
        };
        layout_of(
            &self.font_lib,
            &self.theme,
            &prepared,
            &self.memory,
            Some(dirty.as_slice()),
            false,
        )
    }

    pub fn undo(&mut self) -> Result<(), EditError> {
        self.drop_composition();
        self.anchor = None;
        let rev = self.undo.pop().ok_or(EditError::EmptyHistory)?;
        match rev {
            History::Text(rev) => self.undo_text(rev, true),
            History::Tree(rev) => self.step_tree(rev, true),
        }
    }

    pub fn redo(&mut self) -> Result<(), EditError> {
        self.drop_composition();
        self.anchor = None;
        let rev = self.redo.pop().ok_or(EditError::EmptyHistory)?;
        match rev {
            History::Text(rev) => self.undo_text(rev, false),
            History::Tree(rev) => self.step_tree(rev, false),
        }
    }

    fn undo_text(&mut self, rev: crate::txn::Revision, backward: bool) -> Result<(), EditError> {
        let node_id = rev.node_id.clone();
        let (text, mods, caret, back_text, back_mods, back_caret) = if backward {
            (
                rev.before_text.clone(),
                rev.before_modifiers.clone(),
                rev.caret_before.clone(),
                rev.after_text.clone(),
                rev.after_modifiers.clone(),
                rev.caret_after.clone(),
            )
        } else {
            (
                rev.after_text.clone(),
                rev.after_modifiers.clone(),
                rev.caret_after.clone(),
                rev.before_text.clone(),
                rev.before_modifiers.clone(),
                rev.caret_before.clone(),
            )
        };
        self.write_text(&node_id, &text, mods)?;
        self.caret = caret;
        if let Err(err) = self.apply_txn(&EditTxn::Text {
            node_id: node_id.clone(),
        }) {
            self.write_text(&node_id, &back_text, back_mods)?;
            self.caret = back_caret;
            let slot = if backward {
                &mut self.undo
            } else {
                &mut self.redo
            };
            slot.push(History::Text(rev));
            return Err(err);
        }
        let slot = if backward {
            &mut self.redo
        } else {
            &mut self.undo
        };
        slot.push(History::Text(rev));
        Ok(())
    }

    fn step_tree(&mut self, rev: TreeRev, backward: bool) -> Result<(), EditError> {
        let snap = if backward {
            rev.before.clone()
        } else {
            rev.after.clone()
        };
        let caret = if backward {
            rev.caret_before.clone()
        } else {
            rev.caret_after.clone()
        };
        let fallback = if backward {
            rev.after.clone()
        } else {
            rev.before.clone()
        };
        let fallback_caret = if backward {
            rev.caret_after.clone()
        } else {
            rev.caret_before.clone()
        };
        self.restore_snap(&snap);
        self.caret = caret;
        if let Err(err) = self.relayout() {
            self.restore_snap(&fallback);
            self.caret = fallback_caret;
            let slot = if backward {
                &mut self.undo
            } else {
                &mut self.redo
            };
            slot.push(History::Tree(rev));
            return Err(err);
        }
        let slot = if backward {
            &mut self.redo
        } else {
            &mut self.undo
        };
        slot.push(History::Tree(rev));
        Ok(())
    }

    fn place(&mut self, node_id: &str, pos: TextPos) -> Caret {
        let caret = Caret {
            node_id: node_id.into(),
            char_index: pos.char_index,
        };
        self.anchor = None;
        self.caret = Some(caret.clone());
        caret
    }

    fn finish(
        &mut self,
        node_id: &str,
        before: NodeSnap,
        caret_before: Option<Caret>,
        pos: Result<TextPos, k2f_core::NodeEditError>,
    ) -> Result<Caret, EditError> {
        let pos = match pos {
            Ok(pos) => pos,
            Err(err) => {
                self.restore(&before)?;
                return Err(err.into());
            }
        };
        // The live root is already expanded. This checks the same copy compile
        // lays out, so a cell edit is judged as inline text.
        let prepare_validate = match self.validate_current() {
            Ok(elapsed) => elapsed,
            Err(err) => {
                self.restore(&before)?;
                return Err(err);
            }
        };
        self.prepare_validate = prepare_validate;
        if let Err(err) = self.apply_txn(&EditTxn::Text {
            node_id: node_id.to_string(),
        }) {
            self.restore(&before)?;
            self.apply_txn(&EditTxn::Text {
                node_id: node_id.to_string(),
            })?;
            return Err(err);
        }
        let caret = Caret {
            node_id: node_id.into(),
            char_index: pos.char_index,
        };
        let after = self.snap(node_id)?;
        self.anchor = None;
        self.caret = Some(caret.clone());
        self.undo.push(History::Text(crate::txn::Revision {
            node_id: node_id.into(),
            before_text: before.text,
            before_modifiers: before.modifiers,
            after_text: after.text,
            after_modifiers: after.modifiers,
            caret_before,
            caret_after: Some(caret.clone()),
        }));
        self.redo.clear();
        Ok(caret)
    }

    fn snap(&self, node_id: &str) -> Result<NodeSnap, EditError> {
        let node = find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            node_id,
        )
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(node_id.into())))?;
        let text = source_of(node)
            .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::NotText(node_id.into())))?;
        Ok(NodeSnap {
            node_id: node_id.into(),
            text,
            modifiers: node.modifiers.clone(),
        })
    }

    fn restore(&mut self, snap: &NodeSnap) -> Result<(), EditError> {
        self.write_text(&snap.node_id, &snap.text, snap.modifiers.clone())
    }

    fn write_text(
        &mut self,
        node_id: &str,
        text: &str,
        modifiers: Vec<Modifier>,
    ) -> Result<(), EditError> {
        let node = find_in_trees_mut(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            node_id,
        )
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(node_id.into())))?;
        match &mut node.content {
            NodeContent::Text(slot) => {
                *slot = text.to_string();
                node.modifiers = modifiers;
                Ok(())
            }
            NodeContent::CodeBlock(value) => {
                value.write_canonical(text);
                node.modifiers = modifiers;
                Ok(())
            }
            _ => Err(k2f_core::NodeEditError::NotText(node_id.into()).into()),
        }
    }

    /// Text or code-block source. `Lines` is the joined canonical string.
    /// Math and form values stay on [`Self::node_text`].
    pub(crate) fn source_text(&self, id: &str) -> Option<String> {
        find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .and_then(source_of)
    }

    /// Source a caret can move through. A formula is not an insertion point.
    /// Form values still come from `node_text`; they are not laid out.
    pub(crate) fn edited_text(&self, id: &str) -> Option<String> {
        if self.is_math_node(id) {
            return None;
        }
        if let Some(text) = self.source_text(id) {
            return Some(text);
        }
        find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .and_then(node_text)
        .map(str::to_string)
    }

    pub(crate) fn body_chars(&self, id: &str) -> usize {
        self.edited_text(id)
            .map(|text| text.chars().count())
            .unwrap_or(0)
    }

    pub(crate) fn is_code_block(&self, id: &str) -> bool {
        find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .is_some_and(|node| matches!(node.content, NodeContent::CodeBlock(_)))
    }

    pub(crate) fn snap_tree(&self) -> TreeSnap {
        TreeSnap {
            root: self.package.root.clone(),
            running: self.package.manifest.running_blocks.clone(),
            include_map: self.package.include_map.clone(),
        }
    }

    pub(crate) fn restore_snap(&mut self, snap: &TreeSnap) {
        self.package.root = snap.root.clone();
        self.package.manifest.running_blocks = snap.running.clone();
        self.package.include_map = snap.include_map.clone();
    }

    /// Layout `txns` and push one tree undo step. On failure the snap returns.
    pub(crate) fn record_tree(
        &mut self,
        before: TreeSnap,
        caret_before: Option<Caret>,
        txns: &[EditTxn],
    ) -> Result<(), EditError> {
        if let Err(err) = self.apply_txns(txns) {
            self.restore_snap(&before);
            self.caret = caret_before;
            return Err(err);
        }
        let after = self.snap_tree();
        self.undo.push(History::Tree(TreeRev {
            before,
            after,
            caret_before,
            caret_after: self.caret.clone(),
        }));
        self.redo.clear();
        Ok(())
    }

    fn prepared_manifest(&self) -> Result<Manifest, EditError> {
        prepare_manifest_for_layout(self.package.engine_manifest(), assets_arg(&self.assets))
            .map_err(EditError::Layout)
    }

    /// Time only `prepared_manifest`. Validation of that copy is not included.
    fn validate_current(&self) -> Result<Duration, EditError> {
        let started = Instant::now();
        let prepared = self.prepared_manifest()?;
        let elapsed = started.elapsed();
        validate_manifest(&prepared, &self.vocab)?;
        Ok(elapsed)
    }
}

fn validate_manifest(manifest: &Manifest, vocab: &ThemeVocab) -> Result<(), EditError> {
    validate_semantic_tree(&manifest.root).map_err(validation)?;
    validate_semantic_tree_with_theme_vocab(&manifest.root, vocab).map_err(validation)?;
    validate_manifest_running_blocks(manifest, vocab).map_err(validation)?;
    validate_manifest_node_ids(manifest).map_err(validation)?;
    Ok(())
}

fn source_of(node: &k2f_core::SemanticNode) -> Option<String> {
    match &node.content {
        NodeContent::Text(text) => Some(text.clone()),
        NodeContent::CodeBlock(value) => Some(value.to_canonical_text().into_owned()),
        _ => None,
    }
}

fn assets_arg(assets: &AssetsMap) -> Option<&AssetsMap> {
    (!assets.is_empty()).then_some(assets)
}

fn layout_of(
    fonts: &FontLibrary,
    theme: &Theme,
    manifest: &Manifest,
    memory: &LayoutMemory,
    dirty: Option<&[String]>,
    commit_flow: bool,
) -> Result<SessionLayout, EditError> {
    layout_with_memory(manifest, fonts, theme, memory, dirty, commit_flow)
        .map_err(EditError::Layout)
}
