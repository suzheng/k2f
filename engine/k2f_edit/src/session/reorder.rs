//! Sibling order and stack hints.
//!
//! A move swaps one node with the previous or next sibling in the same parent.
//! It does not merge text, so a form, formula, or code block can change places
//! and keep its payload. It does not write `x` or `y`. Gap and alignment are
//! the stack fields that already exist.

use k2f_core::{
    find_in_trees, find_in_trees_mut, Align, FixedSizeHint, JustifyContent, LayoutHint,
    NodeContent, NodeEditError, RunningBlockNode, SemanticNode, StackDirection, TableDataSource,
};

use crate::error::EditError;
use crate::invalidate::EditTxn;

use super::EditSession;

/// Shown when a drag would write a coordinate. State A has nowhere to put it.
pub const NO_NODE_POSITION: &str = "A box cannot be dragged to a coordinate. Move it earlier or later in the flow, or change the stack gap.";

/// Which adjacent sibling to exchange with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiblingStep {
    Earlier,
    Later,
}

impl EditSession {
    /// Exchange `id` with the previous or next sibling in its parent.
    ///
    /// Already at that end, a table cell, or a sibling in another include file
    /// is rejected and the tree stays. List items keep `list_id`; later markers
    /// in that list are rebuilt. There is no method that sets a node `x` or `y`.
    pub fn move_sibling(&mut self, id: &str, step: SiblingStep) -> Result<(), EditError> {
        let sibs = self.siblings_of(id).ok_or_else(|| {
            EditError::Rejected(format!(
                "'{id}' is not in a flow of siblings. {NO_NODE_POSITION}"
            ))
        })?;
        if sibs.in_table {
            return Err(EditError::Rejected(format!(
                "Cannot swap table cells. Cell order is the table, not a flow of siblings. {NO_NODE_POSITION}"
            )));
        }
        let neighbor = match step {
            SiblingStep::Earlier => sibs.index.checked_sub(1),
            SiblingStep::Later => {
                let next = sibs.index + 1;
                (next < sibs.items.len()).then_some(next)
            }
        };
        let Some(neighbor) = neighbor else {
            let end = match step {
                SiblingStep::Earlier => "first",
                SiblingStep::Later => "last",
            };
            return Err(EditError::Rejected(format!(
                "'{id}' is already {end} in its parent. {NO_NODE_POSITION}"
            )));
        };
        let other = sibs.items[neighbor].id.clone();
        if self.owning_file(id) != self.owning_file(&other) {
            return Err(EditError::Rejected(format!(
                "Cannot move '{id}' across an include file. '{other}' belongs to another file. {NO_NODE_POSITION}"
            )));
        }
        let lo = sibs.index.min(neighbor);
        let hi = sibs.index.max(neighbor);
        let earlier_after = sibs.items[hi].id.clone();
        let later_after = sibs.items[lo].id.clone();
        let earlier_list = self.list_key(&earlier_after);
        let later_list = self.list_key(&later_after);
        let parent_id = sibs.parent_id.clone();

        self.drop_composition();
        let snap = self.snap_tree();
        let caret = self.caret.clone();
        if let Err(err) = swap_siblings(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            &parent_id,
            lo,
            hi,
        ) {
            self.restore_snap(&snap);
            self.caret = caret;
            return Err(err);
        }
        let mut txns = Vec::new();
        push_list(&mut txns, &earlier_after, earlier_list);
        push_list(&mut txns, &later_after, later_list);
        txns.push(EditTxn::Flow {
            node_id: earlier_after,
        });
        txns.push(EditTxn::Flow {
            node_id: later_after,
        });
        self.record_tree(snap, caret, &txns)
    }

    /// Set the stack `gap` in millipoints. A node that is not a stack is rejected.
    pub fn set_stack_gap(&mut self, id: &str, gap: i64) -> Result<(), EditError> {
        if gap < 0 {
            return Err(EditError::Rejected(format!(
                "Stack gap must be zero or more millipoints, not {gap}."
            )));
        }
        self.commit_stack(id, Some(gap), None)
    }

    /// Set the stack `align_items`. A node that is not a stack is rejected.
    pub fn set_align_items(&mut self, id: &str, align: Align) -> Result<(), EditError> {
        self.commit_stack(id, None, Some(align))
    }

    fn list_key(&self, id: &str) -> Option<String> {
        let node = find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )?;
        if node.role != "list_item" {
            return None;
        }
        node.list_id.clone()
    }

    fn commit_stack(
        &mut self,
        id: &str,
        gap: Option<i64>,
        align: Option<Align>,
    ) -> Result<(), EditError> {
        let hint = {
            let node = find_in_trees(
                &self.package.root,
                &self.package.manifest.running_blocks,
                id,
            )
            .ok_or_else(|| EditError::Node(NodeEditError::UnknownId(id.into())))?;
            plan_stack(node, gap, align)?
        };
        let Some(hint) = hint else {
            return Ok(());
        };
        self.drop_composition();
        let snap = self.snap_tree();
        let caret = self.caret.clone();
        let Some(node) = find_in_trees_mut(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            id,
        ) else {
            self.restore_snap(&snap);
            self.caret = caret;
            return Err(EditError::Node(NodeEditError::UnknownId(id.into())));
        };
        node.layout = Some(hint);
        self.record_tree(
            snap,
            caret,
            &[EditTxn::Flow {
                node_id: id.to_string(),
            }],
        )
    }
}

fn push_list(txns: &mut Vec<EditTxn>, id: &str, list_id: Option<String>) {
    let Some(list_id) = list_id else {
        return;
    };
    let txn = EditTxn::List {
        list_id,
        from_id: id.to_string(),
    };
    if !txns.iter().any(|have| have == &txn) {
        txns.push(txn);
    }
}

fn plan_stack(
    node: &SemanticNode,
    gap: Option<i64>,
    align: Option<Align>,
) -> Result<Option<LayoutHint>, EditError> {
    if !matches!(node.content, NodeContent::Container { .. }) {
        return Err(EditError::Rejected(format!(
            "'{}' is not a stack. Gap and alignment are stack hints. {NO_NODE_POSITION}",
            node.id
        )));
    }
    match &node.layout {
        Some(LayoutHint::Stack {
            direction,
            gap: have_gap,
            align_items: have_align,
            justify_content,
            size,
        }) => {
            let gap = gap.unwrap_or(*have_gap);
            let align_items = align.unwrap_or(*have_align);
            if gap == *have_gap && align_items == *have_align {
                return Ok(None);
            }
            Ok(Some(LayoutHint::Stack {
                direction: *direction,
                gap,
                align_items,
                justify_content: *justify_content,
                size: *size,
            }))
        }
        None => {
            let gap = gap.unwrap_or(0);
            let align_items = align.unwrap_or(Align::Stretch);
            if gap == 0 && align_items == Align::Stretch {
                return Ok(None);
            }
            Ok(Some(LayoutHint::Stack {
                direction: StackDirection::Vertical,
                gap,
                align_items,
                justify_content: JustifyContent::Start,
                size: FixedSizeHint::default(),
            }))
        }
        Some(LayoutHint::Grid { .. } | LayoutHint::Overlay { .. } | LayoutHint::Columns { .. }) => {
            Err(EditError::Rejected(format!(
                "'{}' is not a stack. Gap and alignment are stack hints. {NO_NODE_POSITION}",
                node.id
            )))
        }
    }
}

fn swap_siblings(
    root: &mut SemanticNode,
    running: &mut [RunningBlockNode],
    parent_id: &str,
    i: usize,
    j: usize,
) -> Result<(), EditError> {
    if swap_in(root, parent_id, i, j)? {
        return Ok(());
    }
    for block in running {
        if swap_in(&mut block.node, parent_id, i, j)? {
            return Ok(());
        }
    }
    Err(EditError::Node(NodeEditError::UnknownId(parent_id.into())))
}

fn swap_in(
    node: &mut SemanticNode,
    parent_id: &str,
    i: usize,
    j: usize,
) -> Result<bool, EditError> {
    if node.id == parent_id {
        let NodeContent::Container { children } = &mut node.content else {
            return Err(EditError::Rejected(format!(
                "'{parent_id}' is not a container, so its children cannot move."
            )));
        };
        if i >= children.len() || j >= children.len() || i == j {
            return Err(EditError::Rejected(
                "That sibling is no longer next to this one.".into(),
            ));
        }
        children.swap(i, j);
        return Ok(true);
    }
    match &mut node.content {
        NodeContent::Container { children } => {
            for child in children.iter_mut() {
                if swap_in(child, parent_id, i, j)? {
                    return Ok(true);
                }
            }
        }
        NodeContent::Table(spec) => {
            if let TableDataSource::Inline { rows } = &mut spec.data {
                for row in rows.iter_mut() {
                    for cell in row.iter_mut() {
                        if swap_in(cell, parent_id, i, j)? {
                            return Ok(true);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    Ok(false)
}
