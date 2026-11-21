//! Replace a formula's TeX. Page strokes are not an insertion point.
//!
//! `layout_math_tex` returns `Err` for a bad source. It does not return
//! geometry plus a diagnostic. The new string stays only when layout succeeds.

use k2f_core::{find_in_trees, nfc, replace_node_text, NodeContent};

use crate::error::EditError;
use crate::invalidate::EditTxn;

use super::EditSession;

impl EditSession {
    /// Replace `NodeContent::Math` after one NFC pass.
    ///
    /// On failure State A and the caret return to the pre-call values and
    /// the undo stack does not grow. The following flow is dirty, same as a
    /// role change, because the height may move later pages and headers.
    pub fn replace_math_source(&mut self, id: &str, tex: &str) -> Result<(), EditError> {
        self.drop_composition();
        let current = self.math_tex(id)?;
        let next = nfc(tex);
        if next == current {
            return Ok(());
        }
        let snap = self.snap_tree();
        let caret_before = self.caret.clone();
        let anchor_before = self.anchor.clone();
        replace_node_text(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            id,
            &next,
        )?;
        if self.caret.as_ref().is_some_and(|caret| caret.node_id == id) {
            self.caret = None;
            self.anchor = None;
        }
        if let Err(err) = self.record_tree(
            snap,
            caret_before,
            &[EditTxn::Flow {
                node_id: id.to_string(),
            }],
        ) {
            self.anchor = anchor_before;
            return Err(err);
        }
        Ok(())
    }

    /// A formula has no body caret. Typing, deleting, and pasting into one
    /// are rejected so the TeX string is only replaced as a whole.
    pub(crate) fn reject_math_typing(&self, id: &str) -> Result<(), EditError> {
        if self.is_math_node(id) {
            Err(EditError::Rejected(format!(
                "Formula '{id}' is edited as TeX source. This version does not type on formula strokes."
            )))
        } else {
            Ok(())
        }
    }

    pub(crate) fn is_math_node(&self, id: &str) -> bool {
        find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .is_some_and(|node| matches!(node.content, NodeContent::Math(_)))
    }

    fn math_tex(&self, id: &str) -> Result<String, EditError> {
        let node = find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))?;
        match &node.content {
            NodeContent::Math(tex) => Ok(tex.clone()),
            _ => Err(EditError::Rejected(format!(
                "'{id}' is not a formula. This command replaces TeX source."
            ))),
        }
    }
}
