use std::collections::BTreeMap;

use k2f_core::{Modifier, RunningBlockNode, SemanticNode};

use crate::Caret;

pub(crate) struct NodeSnap {
    pub node_id: String,
    pub text: String,
    pub modifiers: Vec<Modifier>,
}

pub(crate) struct Revision {
    pub node_id: String,
    pub before_text: String,
    pub before_modifiers: Vec<Modifier>,
    pub after_text: String,
    pub after_modifiers: Vec<Modifier>,
    pub caret_before: Option<Caret>,
    pub caret_after: Option<Caret>,
}

#[derive(Clone)]
pub(crate) struct TreeSnap {
    pub root: SemanticNode,
    pub running: Vec<RunningBlockNode>,
    pub include_map: BTreeMap<String, String>,
}

/// One undo step. Text keeps the byte transaction. Structure stores the tree.
pub(crate) enum History {
    Text(Revision),
    Tree(TreeRev),
}

pub(crate) struct TreeRev {
    pub before: TreeSnap,
    pub after: TreeSnap,
    pub caret_before: Option<Caret>,
    pub caret_after: Option<Caret>,
}
