//! Insert paragraphs, headings, list items, rules, tables, and page breaks.

use std::collections::BTreeMap;

use k2f_core::{
    apply_role, BreakBefore, FixedSizeHint, GridTrack, JustifyContent, LayoutHint, ListMarkerType,
    NodeContent, SemanticNode, StackDirection, TableDataSource, TableSpec,
};
use k2f_package::Package;

use crate::error::EditError;
use crate::invalidate::EditTxn;
use crate::Caret;

use super::split::paragraph;
use super::EditSession;

impl EditSession {
    /// Clone a paged package's fonts and theme into an empty body. Does not read system fonts.
    pub fn blank_from(template: &Package) -> Package {
        let mut package = template.clone();
        package.include_map = BTreeMap::new();
        package.lock_json = None;
        package.signatures_json = None;
        package.assets.clear();
        package.manifest.running_blocks.clear();
        package.root = SemanticNode {
            id: "root".into(),
            role: "document".into(),
            content: NodeContent::Container {
                children: vec![paragraph("body", "body", String::new(), Vec::new())],
            },
            ..Default::default()
        };
        package
    }

    pub fn insert_paragraph(&mut self) -> Result<Caret, EditError> {
        self.insert_text_block("body", None)
    }

    pub fn insert_heading(&mut self, level: u8) -> Result<Caret, EditError> {
        let role = match level {
            1 => "h1",
            2 => "h2",
            3 => "h3",
            4 => "h4",
            _ => return Err(EditError::Rejected("heading level must be 1 to 4".into())),
        };
        self.insert_text_block(role, None)
    }

    pub fn insert_list_near_caret(&mut self) -> Result<Caret, EditError> {
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let sibs = self
            .siblings_of(&caret.node_id)
            .ok_or_else(|| EditError::Rejected("nowhere to insert".into()))?;
        if sibs.in_table {
            return Err(EditError::Rejected(
                "Cannot insert a list item inside a table cell.".into(),
            ));
        }
        let current = k2f_core::find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            &caret.node_id,
        );
        let (list_id, marker) = match current {
            Some(node) if node.role == "list_item" => (
                node.list_id.clone().unwrap_or_else(|| "list".into()),
                node.marker_type.unwrap_or(ListMarkerType::Number),
            ),
            _ => (
                format!("list{}", self.taken_ids().len()),
                ListMarkerType::Number,
            ),
        };
        let id = self.fresh_id(&sibs.parent_id, "li")?;
        let mut child = paragraph(&id, "list_item", String::new(), Vec::new());
        child.list_id = Some(list_id.clone());
        child.marker_type = Some(marker);
        self.insert_node(
            &sibs.parent_id,
            sibs.index + 1,
            child,
            Some(Caret {
                node_id: id.clone(),
                char_index: k2f_core::CharPos(0),
            }),
            EditTxn::List {
                list_id,
                from_id: id,
            },
        )
    }

    pub fn insert_rule(&mut self) -> Result<Caret, EditError> {
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let sibs = self
            .siblings_of(&caret.node_id)
            .ok_or_else(|| EditError::Rejected("nowhere to insert".into()))?;
        if sibs.in_table {
            return Err(EditError::Rejected(
                "Cannot insert a rule across a table cell.".into(),
            ));
        }
        let id = self.fresh_id(&sibs.parent_id, "rule")?;
        let node = SemanticNode {
            id: id.clone(),
            role: "rule".into(),
            content: NodeContent::Container { children: vec![] },
            layout: Some(LayoutHint::Stack {
                direction: StackDirection::Vertical,
                gap: 0,
                align_items: Default::default(),
                justify_content: JustifyContent::Start,
                size: FixedSizeHint {
                    width: None,
                    height: Some(k2f_core::Pt(1500)),
                },
            }),
            ..Default::default()
        };
        self.insert_node(
            &sibs.parent_id,
            sibs.index + 1,
            node,
            None,
            EditTxn::Role { node_id: id },
        )
    }

    pub fn insert_table(&mut self) -> Result<Caret, EditError> {
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let sibs = self
            .siblings_of(&caret.node_id)
            .ok_or_else(|| EditError::Rejected("nowhere to insert".into()))?;
        if sibs.in_table {
            return Err(EditError::Rejected(
                "Cannot insert a table across a table cell.".into(),
            ));
        }
        let id = self.fresh_id(&sibs.parent_id, "table")?;
        let cell = |suffix: &str, text: &str| {
            paragraph(&format!("{id}.{suffix}"), "body", text.into(), Vec::new())
        };
        let node = SemanticNode {
            id: id.clone(),
            role: "table".into(),
            content: NodeContent::Table(TableSpec {
                column_widths: vec![GridTrack::Fr { fr: 1 }, GridTrack::Fr { fr: 1 }],
                header_rows: 0,
                gap: 4_000,
                row_gap: None,
                column_gap: None,
                data: TableDataSource::Inline {
                    rows: vec![
                        vec![cell("a", ""), cell("b", "")],
                        vec![cell("c", ""), cell("d", "")],
                    ],
                },
            }),
            ..Default::default()
        };
        let first = format!("{id}.a");
        self.insert_node(
            &sibs.parent_id,
            sibs.index + 1,
            node,
            Some(Caret {
                node_id: first,
                char_index: k2f_core::CharPos(0),
            }),
            EditTxn::Role { node_id: id },
        )
    }

    /// The next paragraph starts on a new page. No coordinates are written.
    pub fn insert_page_break(&mut self) -> Result<Caret, EditError> {
        self.ensure_vocab("body", None)?;
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let sibs = self
            .siblings_of(&caret.node_id)
            .ok_or_else(|| EditError::Rejected("nowhere to insert".into()))?;
        if sibs.in_table {
            return Err(EditError::Rejected(
                "Cannot insert a page break across a table cell.".into(),
            ));
        }
        let id = self.fresh_id(&sibs.parent_id, "p")?;
        let mut child = paragraph(&id, "body", String::new(), Vec::new());
        apply_role(&mut child, "body", None);
        child.break_before = BreakBefore::Page;
        self.insert_node(
            &sibs.parent_id,
            sibs.index + 1,
            child,
            Some(Caret {
                node_id: id.clone(),
                char_index: k2f_core::CharPos(0),
            }),
            EditTxn::Role { node_id: id },
        )
    }

    fn insert_text_block(&mut self, role: &str, variant: Option<&str>) -> Result<Caret, EditError> {
        self.ensure_vocab(role, variant)?;
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let sibs = self
            .siblings_of(&caret.node_id)
            .ok_or_else(|| EditError::Rejected("nowhere to insert".into()))?;
        if sibs.in_table {
            return Err(EditError::Rejected(
                "Cannot insert a paragraph across a table cell.".into(),
            ));
        }
        let id = self.fresh_id(&sibs.parent_id, "p")?;
        let mut child = paragraph(&id, role, String::new(), Vec::new());
        apply_role(&mut child, role, variant);
        self.insert_node(
            &sibs.parent_id,
            sibs.index + 1,
            child,
            Some(Caret {
                node_id: id.clone(),
                char_index: k2f_core::CharPos(0),
            }),
            EditTxn::Role { node_id: id },
        )
    }

    fn insert_node(
        &mut self,
        parent_id: &str,
        index: usize,
        child: SemanticNode,
        place: Option<Caret>,
        txn: EditTxn,
    ) -> Result<Caret, EditError> {
        let before = self.snap_tree();
        let caret_before = self.caret.clone();
        k2f_core::insert_child(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            parent_id,
            index,
            child,
        )?;
        if let Some(caret) = place {
            self.anchor = None;
            self.caret = Some(caret);
        }
        self.record_tree(before, caret_before, &[txn])?;
        self.caret.clone().ok_or(EditError::NoCaret)
    }

    pub(crate) fn ensure_vocab(&self, role: &str, variant: Option<&str>) -> Result<(), EditError> {
        let entry = self
            .vocab
            .roles
            .get(role)
            .ok_or_else(|| EditError::Rejected(format!("unknown role '{role}'")))?;
        if let Some(variant) = variant {
            if !entry.variants.contains_key(variant) {
                return Err(EditError::Rejected(format!(
                    "unknown variant '{variant}' for role '{role}'"
                )));
            }
        }
        Ok(())
    }
}
