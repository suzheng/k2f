//! Enter splits one text node into two. The new id stays in the same include file.

use k2f_core::{
    commit_text_modifiers, find_in_trees_mut, BytePos, CharPos, NodeContent, SemanticNode,
};

use crate::error::EditError;
use crate::invalidate::EditTxn;
use crate::Caret;

use super::mods::split_at;
use super::EditSession;

impl EditSession {
    pub fn enter(&mut self) -> Result<Caret, EditError> {
        self.drop_composition();
        if let Some(caret) = self.caret.clone() {
            self.reject_math_typing(&caret.node_id)?;
        }
        self.delete_selection()?;
        let Some(caret) = self.caret.clone() else {
            return Err(EditError::NoCaret);
        };
        if self.is_code_block(&caret.node_id) {
            let body = self.source_text(&caret.node_id).ok_or_else(|| {
                EditError::Node(k2f_core::NodeEditError::NotText(caret.node_id.clone()))
            })?;
            let at = caret.byte_in(&body).ok_or_else(|| {
                EditError::Validation(format!(
                    "char index {} is outside '{}'",
                    caret.char_index, caret.node_id
                ))
            })?;
            return self.insert_bytes(&caret.node_id, at, "\n");
        }
        self.split_at_caret()
    }

    fn split_at_caret(&mut self) -> Result<Caret, EditError> {
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let node = k2f_core::find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            &caret.node_id,
        )
        .ok_or_else(|| {
            EditError::Node(k2f_core::NodeEditError::UnknownId(caret.node_id.clone()))
        })?;
        let NodeContent::Text(text) = &node.content else {
            return Err(EditError::Rejected(
                "This version splits text paragraphs only.".into(),
            ));
        };
        let text = text.clone();
        let at = caret.byte_in(&text).ok_or_else(|| {
            EditError::Validation(format!(
                "char index {} is outside '{}'",
                caret.char_index, caret.node_id
            ))
        })?;
        let sibs = self.siblings_of(&caret.node_id);
        if sibs.as_ref().is_some_and(|sibs| sibs.in_table) {
            return Err(EditError::Rejected(
                "Cannot split across a table cell.".into(),
            ));
        }
        let parent_id = sibs
            .as_ref()
            .map(|sibs| sibs.parent_id.clone())
            .ok_or_else(|| EditError::Rejected("Cannot split the document root.".into()))?;
        let index = sibs.as_ref().map(|sibs| sibs.index).unwrap_or(0);
        let mapped = self.package.include_map.contains_key(&caret.node_id);
        if mapped {
            self.split_include_root(&caret.node_id, at)
        } else {
            self.split_sibling(&caret.node_id, &parent_id, index, at)
        }
    }

    fn split_sibling(
        &mut self,
        id: &str,
        parent_id: &str,
        index: usize,
        at: BytePos,
    ) -> Result<Caret, EditError> {
        let before = self.snap_tree();
        let caret_before = self.caret.clone();
        let (role, list_id, marker, depth, mods, text) = self.text_parts(id)?;
        let (left_mods, right_mods) = split_at(&mods, at.0);
        let left = text[..at.0].to_string();
        let right = text[at.0..].to_string();
        let new_id = self.fresh_id(parent_id, "p")?;
        let list = list_id.clone();
        if let Err(err) = (|| -> Result<(), EditError> {
            let node = text_mut(self, id)?;
            commit_text_modifiers(node, left, left_mods, at.0)?;
            Ok(())
        })() {
            self.restore_snap(&before);
            self.caret = caret_before;
            return Err(err);
        }
        let mut child = paragraph(&new_id, &role, right, right_mods);
        child.list_id = list_id;
        child.marker_type = marker;
        child.depth = depth;
        if let Err(err) = k2f_core::insert_child(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            parent_id,
            index + 1,
            child,
        ) {
            self.restore_snap(&before);
            self.caret = caret_before;
            return Err(err.into());
        }
        let caret = Caret {
            node_id: new_id.clone(),
            char_index: CharPos(0),
        };
        self.anchor = None;
        self.caret = Some(caret.clone());
        let mut txns = vec![
            EditTxn::Text {
                node_id: id.to_string(),
            },
            EditTxn::Text { node_id: new_id },
        ];
        if let Some(list_id) = list {
            if let Some(EditTxn::Text { node_id }) = txns.last().cloned() {
                txns.push(EditTxn::List {
                    list_id,
                    from_id: node_id,
                });
            }
        }
        self.record_tree(before, caret_before, &txns)?;
        Ok(caret)
    }

    fn split_include_root(&mut self, id: &str, at: BytePos) -> Result<Caret, EditError> {
        let before = self.snap_tree();
        let caret_before = self.caret.clone();
        let (role, _, _, _, mods, text) = self.text_parts(id)?;
        if role == "list_item" {
            return Err(EditError::Rejected(
                "Cannot split a list item that is an include file.".into(),
            ));
        }
        let (left_mods, right_mods) = split_at(&mods, at.0);
        let left_id = self.fresh_id(id, "a")?;
        let right_id = self.fresh_id(id, "b")?;
        let left = paragraph(&left_id, &role, text[..at.0].to_string(), left_mods);
        let right = paragraph(&right_id, &role, text[at.0..].to_string(), right_mods);
        let wrapper = if self.vocab.roles.contains_key("section") {
            "section"
        } else {
            role.as_str()
        };
        if let Err(err) = (|| -> Result<(), EditError> {
            let node = text_mut(self, id)?;
            node.role = wrapper.to_string();
            node.variant = None;
            node.modifiers.clear();
            node.list_id = None;
            node.marker_type = None;
            node.content = NodeContent::Container {
                children: vec![left, right],
            };
            Ok(())
        })() {
            self.restore_snap(&before);
            self.caret = caret_before;
            return Err(err);
        }
        let caret = Caret {
            node_id: right_id.clone(),
            char_index: CharPos(0),
        };
        self.anchor = None;
        self.caret = Some(caret.clone());
        self.record_tree(
            before,
            caret_before,
            &[
                EditTxn::Role {
                    node_id: id.to_string(),
                },
                EditTxn::Text { node_id: left_id },
                EditTxn::Text { node_id: right_id },
            ],
        )?;
        Ok(caret)
    }

    fn text_parts(
        &self,
        id: &str,
    ) -> Result<
        (
            String,
            Option<String>,
            Option<k2f_core::ListMarkerType>,
            Option<u32>,
            Vec<k2f_core::Modifier>,
            String,
        ),
        EditError,
    > {
        let node = k2f_core::find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))?;
        let NodeContent::Text(text) = &node.content else {
            return Err(EditError::Node(k2f_core::NodeEditError::NotText(id.into())));
        };
        Ok((
            node.role.clone(),
            node.list_id.clone(),
            node.marker_type,
            node.depth,
            node.modifiers.clone(),
            text.clone(),
        ))
    }
}

pub(crate) fn paragraph(
    id: &str,
    role: &str,
    text: String,
    modifiers: Vec<k2f_core::Modifier>,
) -> SemanticNode {
    let mut node = SemanticNode {
        id: id.into(),
        role: role.into(),
        content: NodeContent::Text(text.clone()),
        modifiers,
        ..Default::default()
    };
    let mods = node.modifiers.clone();
    let _ = commit_text_modifiers(&mut node, text, mods, 0);
    node
}

fn text_mut<'a>(session: &'a mut EditSession, id: &str) -> Result<&'a mut SemanticNode, EditError> {
    find_in_trees_mut(
        &mut session.package.root,
        &mut session.package.manifest.running_blocks,
        id,
    )
    .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))
}
