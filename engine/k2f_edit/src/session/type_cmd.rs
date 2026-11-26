//! Grapheme motion, byte insert and delete, and pre-edit.

use k2f_core::{
    byte_at_char, find_in_trees, replace_node_text, CharPos, NodeContent, NodeEditError,
};
use k2f_layout::{compile_outcome, SessionLayout};
use unicode_segmentation::UnicodeSegmentation;

use crate::caret::{next_grapheme_char, Caret};
use crate::error::EditError;
use crate::invalidate::{dirty_range, DirtyRange, EditTxn};
use crate::session::mark::{caret_mark, line_edges, node_at, range_boxes, CaretMark, GlyphBox};

use super::EditSession;

impl EditSession {
    pub fn relayout_count(&self) -> u64 {
        self.relayouts
    }

    /// Text-measurement cache hits and misses since the session opened.
    pub fn measure_stats(&self) -> (u64, u64) {
        (self.memory.text_hits(), self.memory.text_misses())
    }

    /// Top-level flow items placed by the last committed pagination.
    pub fn pagination_recomputed(&self) -> usize {
        self.memory.items_recomputed()
    }

    /// The two `prepared_manifest` calls in the last committed text edit:
    /// validation, then relayout. Layout is not included.
    pub fn prepare_times(&self) -> (std::time::Duration, std::time::Duration) {
        (self.prepare_validate, self.prepare_relayout)
    }

    /// `layout_with_memory` in the last relayout. Manifest preparation is excluded.
    pub fn layout_time(&self) -> std::time::Duration {
        self.layout_time
    }

    pub fn is_dirty(&self) -> bool {
        self.package.root != self.base_root
            || self.package.manifest.running_blocks != self.base_running
    }

    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    pub fn selection(&self) -> Option<(CharPos, CharPos)> {
        let caret = self.caret.as_ref()?;
        let anchor = self.anchor.as_ref()?;
        if anchor.node_id != caret.node_id || anchor.char_index == caret.char_index {
            return None;
        }
        Some(if anchor.char_index.0 < caret.char_index.0 {
            (anchor.char_index, caret.char_index)
        } else {
            (caret.char_index, anchor.char_index)
        })
    }

    pub fn selected_text(&self) -> Option<String> {
        let spans = self.selected_spans();
        if spans.is_empty() {
            return None;
        }
        let mut parts = Vec::new();
        for span in spans {
            let text = self.edited_text(&span.node_id)?;
            let a = byte_at_char(&text, span.start)?.0;
            let b = byte_at_char(&text, span.end)?.0;
            parts.push(text[a..b].to_string());
        }
        Some(parts.join("\n"))
    }

    /// Place the caret. `extend` keeps the anchor when the new point stays in
    /// the same run of adjacent text siblings.
    pub fn place_caret(&mut self, caret: Caret, extend: bool) {
        self.drop_composition();
        if !extend {
            self.anchor = None;
            self.caret = Some(caret);
            return;
        }
        let Some(current) = self.caret.clone() else {
            self.caret = Some(caret);
            return;
        };
        if self.anchor.is_none() {
            self.anchor = Some(current.clone());
        }
        let anchor = self.anchor.clone().unwrap_or(current);
        if caret.node_id != anchor.node_id
            && self.text_between(&anchor.node_id, &caret.node_id).is_none()
        {
            return;
        }
        self.caret = Some(caret);
    }

    pub fn move_grapheme(&mut self, backward: bool, extend: bool) {
        let Some(caret) = self.caret.clone() else {
            return;
        };
        let Some(text) = self.edited_text(&caret.node_id) else {
            return;
        };
        if backward && caret.char_index.0 == 0 {
            if let Some(prev) = self.adjacent_text(&caret.node_id, true) {
                let len = self.body_chars(&prev);
                self.place_caret(
                    Caret {
                        node_id: prev,
                        char_index: CharPos(len),
                    },
                    extend,
                );
                return;
            }
        }
        if !backward && caret.char_index.0 >= text.chars().count() {
            if let Some(next) = self.adjacent_text(&caret.node_id, false) {
                self.place_caret(
                    Caret {
                        node_id: next,
                        char_index: CharPos(0),
                    },
                    extend,
                );
                return;
            }
        }
        let index = if backward {
            prev_grapheme_char(&text, caret.char_index)
        } else if caret.char_index.0 >= text.chars().count() {
            caret.char_index
        } else {
            next_grapheme_char(&text, caret.char_index)
        };
        self.place_caret(
            Caret {
                node_id: caret.node_id,
                char_index: index,
            },
            extend,
        );
    }

    pub fn move_line_edge(&mut self, to_end: bool, extend: bool) {
        self.drop_composition();
        let Some(caret) = self.caret.clone() else {
            return;
        };
        let Some(text) = self.edited_text(&caret.node_id) else {
            return;
        };
        let Some(node) = node_at(
            &self.display_layout().geometry,
            &caret.node_id,
            &text,
            caret.char_index,
        ) else {
            return;
        };
        let (home, end) = line_edges(node, &text, caret.char_index);
        self.place_caret(
            Caret {
                node_id: caret.node_id,
                char_index: if to_end { end } else { home },
            },
            extend,
        );
    }

    pub fn insert_text(&mut self, text: &str) -> Result<Caret, EditError> {
        if text.is_empty() {
            return self.caret.clone().ok_or(EditError::NoCaret);
        }
        if let Some(caret) = self.caret.clone() {
            self.reject_math_typing(&caret.node_id)?;
        }
        // Enter splits a paragraph. A code block keeps the newline in its source,
        // including a pre-edit that commits `\n`.
        let code = self
            .caret
            .as_ref()
            .is_some_and(|caret| self.is_code_block(&caret.node_id));
        if !code && text.chars().any(|c| c == '\n' || c == '\r') {
            return self.caret.clone().ok_or(EditError::NoCaret);
        }
        self.drop_composition();
        self.delete_selection()?;
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let body = self.plain_text(&caret.node_id)?;
        let at = caret.byte_in(&body).ok_or_else(|| {
            EditError::Validation(format!(
                "char index {} is outside '{}'",
                caret.char_index, caret.node_id
            ))
        })?;
        self.insert_bytes(&caret.node_id, at, text)
    }

    /// Text or code-block source. Another existing kind is `NotText`, not an unknown id.
    fn plain_text(&self, id: &str) -> Result<String, EditError> {
        let node = find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .ok_or_else(|| EditError::Node(NodeEditError::UnknownId(id.into())))?;
        match &node.content {
            NodeContent::Text(_) | NodeContent::CodeBlock(_) => self
                .source_text(id)
                .ok_or_else(|| EditError::Node(NodeEditError::NotText(id.into()))),
            _ => Err(NodeEditError::NotText(id.into()).into()),
        }
    }

    /// Delete the previous grapheme. At character 0 the paragraph stays put.
    pub fn backspace(&mut self) -> Result<Caret, EditError> {
        self.drop_composition();
        if let Some(caret) = self.caret.clone() {
            self.reject_math_typing(&caret.node_id)?;
        }
        if !self.selected_spans().is_empty() {
            self.delete_selection()?;
            return Ok(self.kept_caret());
        }
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        if caret.char_index.0 == 0 {
            if self.is_code_block(&caret.node_id) {
                return Ok(caret);
            }
            return self.merge_backward();
        }
        let body = self.edited_text(&caret.node_id).unwrap_or_default();
        let prev = prev_grapheme_char(&body, caret.char_index);
        self.delete_span(&caret.node_id, prev, caret.char_index)
    }

    /// Delete the next grapheme. At the end of the node this is a no-op.
    pub fn delete_forward(&mut self) -> Result<Caret, EditError> {
        self.drop_composition();
        if let Some(caret) = self.caret.clone() {
            self.reject_math_typing(&caret.node_id)?;
        }
        if !self.selected_spans().is_empty() {
            self.delete_selection()?;
            return Ok(self.kept_caret());
        }
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let body = self.edited_text(&caret.node_id).unwrap_or_default();
        if caret.char_index.0 >= body.chars().count() {
            return Ok(caret);
        }
        let next = next_grapheme_char(&body, caret.char_index);
        self.delete_span(&caret.node_id, caret.char_index, next)
    }

    /// Replace one node's whole string. Body text uses the invalidation rules.
    /// A formula goes through [`EditSession::replace_math_source`] so a failed
    /// layout does not keep the new TeX. A form value stays out of layout:
    /// the box size is reserved, and the pagination log is dropped so the
    /// next layout cannot reuse old glyphs.
    pub fn write_node_text(&mut self, id: &str, text: &str) -> Result<(), EditError> {
        if self.is_math_node(id) {
            return self.replace_math_source(id, text);
        }
        self.drop_composition();
        replace_node_text(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            id,
            text,
        )?;
        self.anchor = None;
        match dirty_range(
            &self.package.root,
            &EditTxn::Text {
                node_id: id.to_string(),
            },
        ) {
            DirtyRange::Skip => self.memory.discard_flow(),
            DirtyRange::Nodes(ids) => self.relayout_ids(Some(&ids))?,
        }
        if let Some(caret) = self.caret.clone() {
            if caret.node_id == id {
                let count = self.body_chars(id);
                self.caret = Some(Caret {
                    node_id: caret.node_id,
                    char_index: CharPos(caret.char_index.0.min(count)),
                });
            }
        }
        Ok(())
    }

    /// Layout `text` at the caret without touching State A.
    pub fn set_preedit(&mut self, text: &str) -> Result<(), EditError> {
        if text.is_empty() {
            self.drop_composition();
            return Ok(());
        }
        if let Some(caret) = self.caret.clone() {
            self.reject_math_typing(&caret.node_id)?;
        }
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let layout = self.preview_preedit(&caret, text)?;
        self.preedit = text.to_string();
        self.preview = Some(layout);
        Ok(())
    }

    pub fn commit_preedit(&mut self) -> Result<Caret, EditError> {
        let text = std::mem::take(&mut self.preedit);
        self.preview = None;
        if text.is_empty() {
            return self.caret.clone().ok_or(EditError::NoCaret);
        }
        self.insert_text(&text)
    }

    pub fn caret_mark(&self) -> Option<CaretMark> {
        let caret = self.display_caret()?;
        let text = self.display_text(&caret.node_id)?;
        caret_mark(&self.display_layout().geometry, &text, &caret)
    }

    /// Character span of the original node that the pending pre-edit replaces.
    pub(super) fn preedit_span(&self, caret: &Caret) -> (CharPos, CharPos) {
        if let Some((start, end)) = self.selection() {
            if self
                .caret
                .as_ref()
                .is_some_and(|held| held.node_id == caret.node_id)
            {
                return (start, end);
            }
        }
        (caret.char_index, caret.char_index)
    }

    pub fn selection_boxes(&self) -> Vec<GlyphBox> {
        let mut boxes = Vec::new();
        for span in self.selected_spans() {
            boxes.extend(range_boxes(
                &self.display_layout().geometry,
                &span.node_id,
                span.start,
                span.end,
            ));
        }
        boxes
    }

    pub fn preedit_boxes(&self) -> Vec<GlyphBox> {
        let Some(caret) = self.caret.as_ref() else {
            return Vec::new();
        };
        if self.preedit.is_empty() {
            return Vec::new();
        }
        let (start, _) = self.preedit_span(caret);
        let end = CharPos(start.0 + self.preedit.chars().count());
        range_boxes(&self.display_layout().geometry, &caret.node_id, start, end)
    }

    pub fn shown_layout(&self) -> &SessionLayout {
        self.display_layout()
    }

    pub fn shown_text(&self, id: &str) -> Option<String> {
        self.display_text(id)
    }

    pub fn cancel_preedit(&mut self) {
        self.drop_composition();
    }

    pub fn clear_caret(&mut self) {
        self.drop_composition();
        self.caret = None;
        self.anchor = None;
    }

    fn kept_caret(&self) -> Caret {
        self.caret.clone().unwrap_or(Caret {
            node_id: self.package.root.id.clone(),
            char_index: CharPos(0),
        })
    }

    /// Commit string from the IME. The pending pre-edit is discarded, not inserted twice.
    pub fn commit_ime_text(&mut self, text: &str) -> Result<Caret, EditError> {
        self.drop_composition();
        if text.is_empty() {
            return self.caret.clone().ok_or(EditError::NoCaret);
        }
        self.insert_text(text)
    }

    /// Geometry and render plan of a full `compile_outcome` on the current package.
    pub fn matches_compile(&self) -> Result<bool, EditError> {
        Ok(self.layout_matches(&self.full_compile()?))
    }

    /// Subset fonts, collapse asset tables on a clone, compile, and pack.
    /// The live root stays expanded and its fonts stay complete.
    /// Asset bytes written on the clone are copied back.
    /// Session geometry becomes the compile result.
    pub fn publish(&mut self) -> Result<Vec<u8>, EditError> {
        self.drop_composition();
        let mut pkg = self.package.clone();
        pkg.signatures_json = None;
        k2f_package::apply_coverage_subset(&mut pkg.fonts).map_err(package)?;
        pkg.collapse_table_assets(&self.table_assets)
            .map_err(package)?;
        let assets: k2f_core::AssetsMap = pkg
            .assets
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let outcome = compile_outcome(
            pkg.engine_manifest(),
            &pkg.theme_json,
            &pkg.fonts,
            (!assets.is_empty()).then_some(&assets),
        )
        .map_err(EditError::Layout)?;
        pkg.set_lock(&outcome.lock).map_err(package)?;
        let bytes = k2f_package::pack_bytes(&pkg).map_err(package)?;
        self.package.assets.clone_from(&pkg.assets);
        self.assets = assets;
        self.layout = SessionLayout {
            geometry: outcome.lock.geometry,
            render_plan: outcome.lock.render_plan,
        };
        Ok(bytes)
    }

    pub(crate) fn drop_composition(&mut self) {
        self.preedit.clear();
        self.preview = None;
    }

    pub(crate) fn display_layout(&self) -> &SessionLayout {
        self.preview.as_ref().unwrap_or(&self.layout)
    }

    fn display_caret(&self) -> Option<Caret> {
        let caret = self.caret.clone()?;
        if self.preedit.is_empty() {
            return Some(caret);
        }
        let (start, _) = self.preedit_span(&caret);
        Some(Caret {
            node_id: caret.node_id,
            char_index: CharPos(start.0 + self.preedit.chars().count()),
        })
    }

    fn display_text(&self, id: &str) -> Option<String> {
        let base = self.edited_text(id)?;
        if self.preedit.is_empty() {
            return Some(base);
        }
        let caret = self.caret.as_ref()?;
        if caret.node_id != id {
            return Some(base);
        }
        let (start, end) = self.preedit_span(caret);
        let at = byte_at_char(&base, start)?.0;
        let to = byte_at_char(&base, end)?.0;
        let mut text = String::with_capacity(base.len() + self.preedit.len());
        text.push_str(&base[..at]);
        text.push_str(&self.preedit);
        text.push_str(&base[to..]);
        Some(text)
    }

    pub(crate) fn delete_span(
        &mut self,
        node_id: &str,
        start: CharPos,
        end: CharPos,
    ) -> Result<Caret, EditError> {
        let body = self
            .edited_text(node_id)
            .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(node_id.into())))?;
        let a = byte_at_char(&body, start).ok_or_else(|| {
            EditError::Validation(format!("char index {} is outside '{node_id}'", start))
        })?;
        let b = byte_at_char(&body, end).ok_or_else(|| {
            EditError::Validation(format!("char index {} is outside '{node_id}'", end))
        })?;
        self.delete_bytes(node_id, a, b)
    }
}

fn prev_grapheme_char(text: &str, index: CharPos) -> CharPos {
    let mut prev = CharPos(0);
    let mut at = 0usize;
    for grapheme in text.graphemes(true) {
        let next = at + grapheme.chars().count();
        if next >= index.0 {
            return prev;
        }
        prev = CharPos(next);
        at = next;
    }
    prev
}

fn package(err: impl std::fmt::Display) -> EditError {
    EditError::Package(err.to_string())
}
