//! Where a node sits among its siblings, and which include file owns it.

use std::collections::BTreeSet;

use k2f_core::{for_each_node, is_valid_node_id, NodeContent, SemanticNode, TableDataSource};

use super::EditSession;

pub(crate) struct Sib {
    pub id: String,
    pub text: bool,
}

/// `in_table` is a direct cell. Those siblings are cells, not paragraphs.
pub(crate) struct Siblings {
    pub parent_id: String,
    pub index: usize,
    pub in_table: bool,
    pub items: Vec<Sib>,
}

impl EditSession {
    pub(crate) fn siblings_of(&self, id: &str) -> Option<Siblings> {
        siblings_in(&self.package.root, id).or_else(|| {
            self.package
                .manifest
                .running_blocks
                .iter()
                .find_map(|block| siblings_in(&block.node, id))
        })
    }

    /// Immediate previous or next text sibling, outside a cell.
    /// A code block is not in that run, so the caret does not step across it.
    pub(crate) fn adjacent_text(&self, id: &str, previous: bool) -> Option<String> {
        let sibs = self.siblings_of(id)?;
        if sibs.in_table || !sibs.items.get(sibs.index).is_some_and(|item| item.text) {
            return None;
        }
        let index = if previous {
            sibs.index.checked_sub(1)?
        } else {
            sibs.index + 1
        };
        let sib = sibs.items.get(index)?;
        sib.text.then(|| sib.id.clone())
    }

    /// Text siblings with no non-text node between `a` and `b`.
    pub(crate) fn text_between(&self, a: &str, b: &str) -> Option<Vec<String>> {
        if a == b {
            return Some(vec![a.to_string()]);
        }
        let sibs = self.siblings_of(a)?;
        if sibs.in_table {
            return None;
        }
        let ia = sibs.index;
        let ib = sibs.items.iter().position(|item| item.id == b)?;
        let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
        let slice = &sibs.items[lo..=hi];
        if slice.iter().any(|item| !item.text) {
            return None;
        }
        Some(slice.iter().map(|item| item.id.clone()).collect())
    }

    pub(crate) fn text_run(&self, id: &str) -> Vec<String> {
        let Some(sibs) = self.siblings_of(id) else {
            return vec![id.to_string()];
        };
        if sibs.in_table || !sibs.items.get(sibs.index).is_some_and(|item| item.text) {
            return vec![id.to_string()];
        }
        let mut lo = sibs.index;
        let mut hi = sibs.index;
        while lo > 0 && sibs.items[lo - 1].text {
            lo -= 1;
        }
        while hi + 1 < sibs.items.len() && sibs.items[hi + 1].text {
            hi += 1;
        }
        sibs.items[lo..=hi]
            .iter()
            .map(|item| item.id.clone())
            .collect()
    }

    /// Include file that owns `id`. `content/root.json` when no ancestor is mapped.
    pub(crate) fn owning_file(&self, id: &str) -> String {
        let map = &self.package.include_map;
        if let Some(path) = map.get(id) {
            return path.clone();
        }
        let mut current = id.to_string();
        while let Some(sibs) = self.siblings_of(&current) {
            if let Some(path) = map.get(&sibs.parent_id) {
                return path.clone();
            }
            if sibs.parent_id == current {
                break;
            }
            current = sibs.parent_id;
        }
        "content/root.json".to_string()
    }

    pub(crate) fn taken_ids(&self) -> BTreeSet<String> {
        let mut ids = BTreeSet::new();
        for_each_node(&self.package.root, &mut |node| {
            ids.insert(node.id.clone());
        });
        for block in &self.package.manifest.running_blocks {
            for_each_node(&block.node, &mut |node| {
                ids.insert(node.id.clone());
            });
        }
        ids
    }

    /// `parent.stemN`, letters digits and underscore only.
    pub(crate) fn fresh_id(&self, parent_id: &str, stem: &str) -> Result<String, crate::EditError> {
        if stem.is_empty() || stem.contains('-') || !stem.chars().all(id_char) {
            return Err(crate::EditError::Rejected(
                "node id suffix must be letters, digits, and underscore".into(),
            ));
        }
        let taken = self.taken_ids();
        for n in 1..10_000 {
            let suffix = format!("{stem}{n}");
            let id = if parent_id.is_empty() {
                suffix
            } else {
                format!("{parent_id}.{suffix}")
            };
            if id.contains('-') || !is_valid_node_id(&id) {
                continue;
            }
            if !taken.contains(&id) {
                return Ok(id);
            }
        }
        Err(crate::EditError::Rejected("no free node id".into()))
    }
}

fn id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn siblings_in(node: &SemanticNode, id: &str) -> Option<Siblings> {
    let (items, in_table) = child_list(node)?;
    if let Some(index) = items.iter().position(|item| item.id == id) {
        return Some(Siblings {
            parent_id: node.id.clone(),
            index,
            in_table,
            items,
        });
    }
    match &node.content {
        NodeContent::Container { children } => {
            children.iter().find_map(|child| siblings_in(child, id))
        }
        NodeContent::Table(spec) => match &spec.data {
            TableDataSource::Inline { rows } => {
                rows.iter().flatten().find_map(|cell| siblings_in(cell, id))
            }
            TableDataSource::Asset { .. } => None,
        },
        _ => None,
    }
}

fn child_list(node: &SemanticNode) -> Option<(Vec<Sib>, bool)> {
    match &node.content {
        NodeContent::Container { children } => Some((sibs(children), false)),
        NodeContent::Table(spec) => match &spec.data {
            TableDataSource::Inline { rows } => {
                let cells: Vec<&SemanticNode> = rows.iter().flatten().collect();
                Some((
                    cells
                        .iter()
                        .map(|cell| Sib {
                            id: cell.id.clone(),
                            text: is_text(cell),
                        })
                        .collect(),
                    true,
                ))
            }
            TableDataSource::Asset { .. } => None,
        },
        _ => None,
    }
}

fn sibs(children: &[SemanticNode]) -> Vec<Sib> {
    children
        .iter()
        .map(|child| Sib {
            id: child.id.clone(),
            text: is_text(child),
        })
        .collect()
}

fn is_text(node: &SemanticNode) -> bool {
    matches!(node.content, NodeContent::Text(_))
}
