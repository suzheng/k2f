//! Backspace at the start of a paragraph joins it with the previous text sibling.

use k2f_core::{commit_text_modifiers, CharPos, NodeContent};

use crate::error::EditError;
use crate::invalidate::{next_list_item, EditTxn};
use crate::Caret;

use super::mods::shift_by;
use super::EditSession;

const CROSS_INCLUDE: &str = "Cannot merge: the previous paragraph is in another include file.";

impl EditSession {
    pub(crate) fn merge_backward(&mut self) -> Result<Caret, EditError> {
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        if caret.char_index.0 != 0 {
            return Ok(caret);
        }
        let Some(prev_id) = self.adjacent_text(&caret.node_id, true) else {
            return Ok(caret);
        };
        if self.owning_file(&prev_id) != self.owning_file(&caret.node_id) {
            return Err(EditError::Rejected(CROSS_INCLUDE.into()));
        }
        let before = self.snap_tree();
        let caret_before = Some(caret.clone());
        let (left_text, left_mods) = self.node_body(&prev_id)?;
        let (right_text, right_mods) = self.node_body(&caret.node_id)?;
        let join = left_text.len();
        let mut mods = left_mods;
        mods.extend(shift_by(&right_mods, join));
        let merged = left_text + &right_text;
        let list_id = self.list_of(&caret.node_id);
        let next = list_id
            .as_ref()
            .and_then(|list| next_list_item(&self.package.root, &caret.node_id, list));
        let survivor_list = self.list_of(&prev_id);
        if let Err(err) = (|| -> Result<(), EditError> {
            let node = k2f_core::find_in_trees_mut(
                &mut self.package.root,
                &mut self.package.manifest.running_blocks,
                &prev_id,
            )
            .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(prev_id.clone())))?;
            commit_text_modifiers(node, merged, mods, join)?;
            k2f_core::remove_node(
                &mut self.package.root,
                &mut self.package.manifest.running_blocks,
                &caret.node_id,
            )?;
            Ok(())
        })() {
            self.restore_snap(&before);
            self.caret = caret_before;
            return Err(err);
        }
        let text = self.node_text(&prev_id).unwrap_or("").to_string();
        let char_index = CharPos(text[..join.min(text.len())].chars().count());
        let caret = Caret {
            node_id: prev_id.clone(),
            char_index,
        };
        self.anchor = None;
        self.caret = Some(caret.clone());
        let mut txns = vec![EditTxn::Text { node_id: prev_id }];
        if let Some(list_id) = survivor_list {
            if let Some(EditTxn::Text { node_id }) = txns.first().cloned() {
                txns.push(EditTxn::List {
                    list_id,
                    from_id: node_id,
                });
            }
        } else if let Some(from_id) = next {
            if let Some(list_id) = list_id {
                txns.push(EditTxn::List { list_id, from_id });
            }
        }
        self.record_tree(before, caret_before, &txns)?;
        Ok(self.caret.clone().unwrap_or(caret))
    }

    fn node_body(&self, id: &str) -> Result<(String, Vec<k2f_core::Modifier>), EditError> {
        let node = k2f_core::find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))?;
        let NodeContent::Text(text) = &node.content else {
            return Err(EditError::Node(k2f_core::NodeEditError::NotText(id.into())));
        };
        Ok((text.clone(), node.modifiers.clone()))
    }

    fn list_of(&self, id: &str) -> Option<String> {
        k2f_core::find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .and_then(|node| node.list_id.clone())
    }
}
