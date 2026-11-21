//! Selection formatting. Only the closed modifier list is written.

use k2f_core::{byte_at_char, find_in_trees_mut, CharPos, NodeContent};

use crate::error::EditError;
use crate::invalidate::EditTxn;

use super::mods::{allowed, toggle};
use super::EditSession;

impl EditSession {
    /// Add, extend, or remove one allowed modifier on each selected text span.
    pub fn toggle_modifier(&mut self, kind: &str, intent: &str) -> Result<(), EditError> {
        if !allowed(kind) {
            return Err(EditError::Rejected(format!(
                "modifier type '{kind}' is not allowed"
            )));
        }
        self.drop_composition();
        let spans = self.selected_spans();
        if spans.is_empty() {
            return Err(EditError::Rejected(
                "format commands need a selection in one paragraph".into(),
            ));
        }
        for span in &spans {
            self.reject_math_typing(&span.node_id)?;
            if self.is_code_block(&span.node_id) {
                return Err(EditError::Rejected(format!(
                    "Cannot format code block '{}'. Code blocks keep their source text and do not take emphasis or links.",
                    span.node_id
                )));
            }
        }
        let mut ranges = Vec::with_capacity(spans.len());
        for span in &spans {
            let body = self
                .node_text(&span.node_id)
                .ok_or_else(|| {
                    EditError::Node(k2f_core::NodeEditError::UnknownId(span.node_id.clone()))
                })?
                .to_string();
            ranges.push((
                span.node_id.clone(),
                boundary(&body, span.start, &span.node_id)?,
                boundary(&body, span.end, &span.node_id)?,
            ));
        }
        let before = self.snap_tree();
        let caret_before = self.caret.clone();
        for (id, start, end) in &ranges {
            let node = find_in_trees_mut(
                &mut self.package.root,
                &mut self.package.manifest.running_blocks,
                id,
            )
            .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.clone())))?;
            if !matches!(node.content, NodeContent::Text(_)) {
                self.restore_snap(&before);
                self.caret = caret_before;
                return Err(EditError::Node(k2f_core::NodeEditError::NotText(
                    id.clone(),
                )));
            }
            toggle(&mut node.modifiers, *start, *end, kind, intent);
        }
        let txns: Vec<EditTxn> = ranges
            .iter()
            .map(|(id, _, _)| EditTxn::Text {
                node_id: id.clone(),
            })
            .collect();
        self.record_tree(before, caret_before, &txns)
    }

    pub fn toggle_emphasis(&mut self) -> Result<(), EditError> {
        self.toggle_modifier("emphasis", "strong")
    }

    pub fn set_link(&mut self, url: &str) -> Result<(), EditError> {
        let url = url.trim();
        if url.is_empty() {
            return Err(EditError::Rejected("link intent needs a URL".into()));
        }
        self.toggle_modifier("link", url)
    }
}

fn boundary(text: &str, index: CharPos, id: &str) -> Result<usize, EditError> {
    byte_at_char(text, index)
        .map(|pos| pos.0)
        .ok_or_else(|| EditError::Validation(format!("char index {index} is outside '{id}'")))
}
