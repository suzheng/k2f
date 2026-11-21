//! Invalidation rules. A transaction goes in; the dirty node set comes out.
//! Layout accepts that set and does not invent a second one.
//!
//! Stop is not a height comparison. A later list marker or page number can
//! change while the edited node's height stays put, so the set names every
//! node whose fragment must be rebuilt.

use k2f_core::{
    find_node, for_each_node, GridTrack, LayoutHint, NodeContent, SemanticNode, TableDataSource,
};

/// What changed. The tree passed to [`dirty_range`] is the tree after the edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditTxn {
    /// Byte insert or delete. Width of the flow is unchanged unless this node
    /// sits on an auto or `fr` track.
    Text { node_id: String },
    /// List markers from `from_id` through the end of `list_id` in that stream.
    /// Add, remove, and marker-kind edits all use this: later labels are
    /// recomputed, not translated.
    List { list_id: String, from_id: String },
    /// Role or variant. Width, `keep_with_next`, or `break_inside` may change,
    /// so pagination continues through the following flow.
    Role { node_id: String },
    /// The node's height may change. Same dirty set as [`EditTxn::Role`].
    /// A later header can change while this height stays put, so the stop
    /// rule is the existing checkpoint, not a height difference of zero.
    Flow { node_id: String },
    /// Form value. The box size is reserved; layout does not run.
    Form,
    /// Column count or gap changed, so the text in that container wraps at a
    /// new width.
    Columns { node_id: String },
    /// A table column track changed (`pt` or `fr`). The whole table is dirty
    /// because every track is resolved again. This is not [`EditTxn::Form`]:
    /// a form value still skips layout, and a form box does not.
    Tracks { node_id: String },
}

/// `Skip` means do not call layout. `Nodes` is the only set layout may see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirtyRange {
    Skip,
    Nodes(Vec<String>),
}

pub fn dirty_range(root: &SemanticNode, txn: &EditTxn) -> DirtyRange {
    match txn {
        EditTxn::Form => DirtyRange::Skip,
        EditTxn::Text { node_id } => text_range(root, node_id),
        EditTxn::List { list_id, from_id } => DirtyRange::Nodes(list_range(root, list_id, from_id)),
        EditTxn::Role { node_id } | EditTxn::Flow { node_id } => {
            DirtyRange::Nodes(role_range(root, node_id))
        }
        EditTxn::Columns { node_id } | EditTxn::Tracks { node_id } => {
            DirtyRange::Nodes(subtree_ids(root, node_id))
        }
    }
}

/// Next list item in the same stream with the same `list_id`, if any.
pub(crate) fn next_list_item(root: &SemanticNode, id: &str, list_id: &str) -> Option<String> {
    sibling_list_item(root, id, list_id, true)
}

/// Previous list item in the same stream with the same `list_id`, if any.
pub(crate) fn prev_list_item(root: &SemanticNode, id: &str, list_id: &str) -> Option<String> {
    sibling_list_item(root, id, list_id, false)
}

fn text_range(root: &SemanticNode, node_id: &str) -> DirtyRange {
    let Some(node) = find_node(root, node_id) else {
        return DirtyRange::Nodes(vec![node_id.to_string()]);
    };
    if matches!(node.content, NodeContent::FormField(_)) {
        return DirtyRange::Skip;
    }
    // Auto tracks hug content via `resolve_tracks_with_intrinsics`. `fr`
    // tracks take what remains, so a taller preceding sibling on the same
    // grid changes every cell. Tables reject auto columns; a cell edit still
    // dirties the whole table because row height and repeated headers are
    // table-wide. A plain vertical paragraph is only itself.
    if let Some(container) = outermost_track(root, node_id) {
        return DirtyRange::Nodes(ids_under(container));
    }
    DirtyRange::Nodes(vec![node_id.to_string()])
}

fn list_range(root: &SemanticNode, list_id: &str, from_id: &str) -> Vec<String> {
    let Some(stream) = stream_with(root, from_id) else {
        return vec![from_id.to_string()];
    };
    let mut on = false;
    let mut out = Vec::new();
    for node in stream {
        if node.id == from_id {
            on = true;
        }
        if on && node.role == "list_item" && node.list_id.as_deref() == Some(list_id) {
            push_ids(node, &mut out);
        }
    }
    if out.is_empty() {
        out.push(from_id.to_string());
    }
    out
}

fn role_range(root: &SemanticNode, node_id: &str) -> Vec<String> {
    let mut out = subtree_ids(root, node_id);
    let NodeContent::Container { children } = &root.content else {
        return out;
    };
    let mut on = false;
    for child in children {
        if !on && contains(child, node_id) {
            on = true;
        }
        if on {
            push_ids(child, &mut out);
        }
    }
    out
}

fn subtree_ids(root: &SemanticNode, node_id: &str) -> Vec<String> {
    match find_node(root, node_id) {
        Some(node) => ids_under(node),
        None => vec![node_id.to_string()],
    }
}

fn ids_under(node: &SemanticNode) -> Vec<String> {
    let mut out = Vec::new();
    push_ids(node, &mut out);
    out
}

fn push_ids(node: &SemanticNode, out: &mut Vec<String>) {
    for_each_node(node, &mut |n| {
        if !out.iter().any(|id| id == &n.id) {
            out.push(n.id.clone());
        }
    });
}

fn contains(node: &SemanticNode, id: &str) -> bool {
    find_node(node, id).is_some()
}

/// A grid or table whose track sizes depend on more than the edited cell.
fn track_dependent(node: &SemanticNode) -> bool {
    if matches!(node.content, NodeContent::Table(_)) {
        return true;
    }
    let Some(LayoutHint::Grid { columns, rows, .. }) = &node.layout else {
        return false;
    };
    if rows.is_empty() {
        return true;
    }
    columns
        .iter()
        .chain(rows.iter())
        .any(|track| track.is_auto() || matches!(track, GridTrack::Fr { .. }))
}

fn outermost_track<'a>(root: &'a SemanticNode, id: &str) -> Option<&'a SemanticNode> {
    fn walk<'a>(node: &'a SemanticNode, id: &str, found: &mut Option<&'a SemanticNode>) -> bool {
        let hit = if node.id == id {
            true
        } else {
            match &node.content {
                NodeContent::Container { children } => {
                    children.iter().any(|child| walk(child, id, found))
                }
                NodeContent::Table(spec) => match &spec.data {
                    TableDataSource::Inline { rows } => {
                        rows.iter().flatten().any(|cell| walk(cell, id, found))
                    }
                    TableDataSource::Asset { .. } => false,
                },
                _ => false,
            }
        };
        if hit && track_dependent(node) {
            *found = Some(node);
        }
        hit
    }
    let mut found = None;
    walk(root, id, &mut found);
    found
}

fn stream_with<'a>(node: &'a SemanticNode, id: &str) -> Option<&'a [SemanticNode]> {
    match &node.content {
        NodeContent::Container { children } => {
            if children.iter().any(|child| child.id == id) {
                return Some(children);
            }
            for child in children {
                if let Some(found) = stream_with(child, id) {
                    return Some(found);
                }
            }
        }
        NodeContent::Table(spec) => {
            if let TableDataSource::Inline { rows } = &spec.data {
                for row in rows {
                    if row.iter().any(|cell| cell.id == id) {
                        return Some(row);
                    }
                    for cell in row {
                        if let Some(found) = stream_with(cell, id) {
                            return Some(found);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    None
}

fn sibling_list_item(
    root: &SemanticNode,
    id: &str,
    list_id: &str,
    forward: bool,
) -> Option<String> {
    let stream = stream_with(root, id)?;
    let index = stream.iter().position(|node| node.id == id)?;
    let range: Vec<usize> = if forward {
        (index + 1..stream.len()).collect()
    } else {
        (0..index).rev().collect()
    };
    range.into_iter().find_map(|i| {
        let node = &stream[i];
        (node.role == "list_item" && node.list_id.as_deref() == Some(list_id))
            .then(|| node.id.clone())
    })
}
