//! Why an edit-mode click did not place a caret.

use k2f_core::{find_in_trees, NodeContent, RunningBlockNode, SemanticNode, TableDataSource};
use k2f_edit::NO_NODE_POSITION;

pub(super) enum ClickMiss {
    /// The point is outside every geometry box.
    Outside,
    /// A box was hit, and this sentence is for the status bar.
    Explained(String),
    /// Formula strokes are not a caret. The reader opens the TeX source.
    MathSource { id: String, page: usize },
}

pub(super) fn tex_status(id: &str) -> String {
    format!(
        "Editing the TeX source of formula '{id}'. This version does not place a caret on formula strokes."
    )
}

impl ClickMiss {
    pub(super) fn status(&self) -> String {
        match self {
            ClickMiss::Outside => format!("Clicked a region with no text. {NO_NODE_POSITION}"),
            ClickMiss::Explained(reason) => reason.clone(),
            ClickMiss::MathSource { id, .. } => tex_status(id),
        }
    }
}

pub(super) fn explain(
    root: &SemanticNode,
    running: &[RunningBlockNode],
    ids: &[String],
) -> ClickMiss {
    for id in ids {
        if let Some(node) = find_in_trees(root, running, id) {
            return ClickMiss::Explained(describe(node));
        }
    }
    ClickMiss::Outside
}

fn describe(node: &SemanticNode) -> String {
    let id = node.id.as_str();
    match &node.content {
        NodeContent::Math(_) => tex_status(id),
        NodeContent::Image { .. } => format!(
            "Clicked image '{id}'. Drag its right or bottom edge to change the declared size. {NO_NODE_POSITION}"
        ),
        NodeContent::FormField(_) => format!(
            "Clicked form field '{id}'. Drag its right or bottom edge to change the box. {NO_NODE_POSITION}"
        ),
        NodeContent::Table(spec) if matches!(spec.data, TableDataSource::Asset { .. }) => format!(
            "Clicked asset table '{id}'. The cells are not in the document tree. {NO_NODE_POSITION}"
        ),
        _ => format!(
            "Clicked {} '{id}', which has no editable text. {NO_NODE_POSITION}",
            node.role
        ),
    }
}
