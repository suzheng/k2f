//! List membership and role changes. Menus arrive later; these methods exist
//! so the invalidation rules can be driven on a real package.

use k2f_core::{apply_role, insert_child, remove_node, ListMarkerType, SemanticNode};

use crate::error::EditError;
use crate::invalidate::{next_list_item, prev_list_item, EditTxn};

use super::EditSession;

impl EditSession {
    /// Insert a list item. Later markers in that list are rebuilt with it.
    pub fn insert_list_item(
        &mut self,
        parent_id: &str,
        index: usize,
        child: SemanticNode,
    ) -> Result<(), EditError> {
        let list_id = child.list_id.clone().ok_or_else(|| {
            EditError::Validation(format!("list item '{}' is missing list_id", child.id))
        })?;
        let from_id = child.id.clone();
        let snap = self.snap_tree();
        insert_child(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            parent_id,
            index,
            child,
        )?;
        self.commit(snap, &EditTxn::List { list_id, from_id })
    }

    /// Remove a list item. The item that slides into its place is rebuilt,
    /// and so is every later marker in the list.
    pub fn remove_list_item(&mut self, id: &str) -> Result<(), EditError> {
        let list_id = self.list_id_of(id)?;
        let from_id = next_list_item(&self.package.root, id, &list_id)
            .or_else(|| prev_list_item(&self.package.root, id, &list_id));
        let snap = self.snap_tree();
        remove_node(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            id,
        )?;
        let txn = match from_id {
            Some(from_id) => EditTxn::List { list_id, from_id },
            None => EditTxn::Text {
                node_id: parent_id_or_root(&snap.root, id),
            },
        };
        self.commit(snap, &txn)
    }

    /// Change a list item's marker kind. Numbering of later items is derived
    /// again; their text height does not have to change.
    pub fn set_list_marker(&mut self, id: &str, marker: ListMarkerType) -> Result<(), EditError> {
        let list_id = self.list_id_of(id)?;
        let snap = self.snap_tree();
        let node = k2f_core::find_in_trees_mut(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            id,
        )
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))?;
        node.marker_type = Some(marker);
        self.commit(
            snap,
            &EditTxn::List {
                list_id,
                from_id: id.to_string(),
            },
        )
    }

    /// Change role and optional variant. Following pagination is dirty because
    /// the new role may change width or `keep_with_next` / `break_inside`.
    pub fn set_role(
        &mut self,
        id: &str,
        role: &str,
        variant: Option<&str>,
    ) -> Result<(), EditError> {
        self.ensure_vocab(role, variant)?;
        let snap = self.snap_tree();
        let node = k2f_core::find_in_trees_mut(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            id,
        )
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))?;
        apply_role(node, role, variant);
        self.commit(
            snap,
            &EditTxn::Role {
                node_id: id.to_string(),
            },
        )
    }

    fn list_id_of(&self, id: &str) -> Result<String, EditError> {
        let node = k2f_core::find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .ok_or_else(|| EditError::Node(k2f_core::NodeEditError::UnknownId(id.into())))?;
        node.list_id
            .clone()
            .ok_or_else(|| EditError::Validation(format!("node '{id}' is not a list item")))
    }

    fn commit(&mut self, snap: crate::txn::TreeSnap, txn: &EditTxn) -> Result<(), EditError> {
        let caret_before = self.caret.clone();
        self.record_tree(snap, caret_before, std::slice::from_ref(txn))
    }
}

fn parent_id_or_root(root: &k2f_core::SemanticNode, id: &str) -> String {
    fn walk(node: &k2f_core::SemanticNode, id: &str) -> Option<String> {
        let children: Vec<&k2f_core::SemanticNode> = match &node.content {
            k2f_core::NodeContent::Container { children } => children.iter().collect(),
            k2f_core::NodeContent::Table(spec) => match &spec.data {
                k2f_core::TableDataSource::Inline { rows } => rows.iter().flatten().collect(),
                k2f_core::TableDataSource::Asset { .. } => return None,
            },
            _ => return None,
        };
        for child in &children {
            if child.id == id {
                return Some(node.id.clone());
            }
        }
        for child in &children {
            if let Some(found) = walk(child, id) {
                return Some(found);
            }
        }
        None
    }
    walk(root, id).unwrap_or_else(|| root.id.clone())
}
