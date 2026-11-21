//! Copy, paste, cut, select-all, and find.
//!
//! An internal clip keeps role, variant, and allowed modifiers. External paste
//! is plain text: font size, color, and unknown modifier types are dropped.

use k2f_core::{
    byte_at_char, commit_text_modifiers, find_in_trees, find_in_trees_mut, nfc, search_trees,
    CharPos, Modifier, NodeContent,
};
use serde_json::Value;

use crate::error::EditError;
use crate::invalidate::EditTxn;
use crate::Caret;

use super::mods::{allowed, clip, shift_by};
use super::split::paragraph;
use super::EditSession;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub node_id: String,
    pub start: CharPos,
    pub end: CharPos,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockClip {
    pub role: String,
    pub variant: Option<String>,
    pub text: String,
    pub modifiers: Vec<Modifier>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PasteClip {
    Inline {
        text: String,
        modifiers: Vec<Modifier>,
    },
    Blocks(Vec<BlockClip>),
}

impl EditSession {
    pub fn selected_spans(&self) -> Vec<Span> {
        let Some(caret) = self.caret.clone() else {
            return Vec::new();
        };
        let Some(anchor) = self.anchor.clone() else {
            return Vec::new();
        };
        if anchor.node_id == caret.node_id {
            if anchor.char_index == caret.char_index {
                return Vec::new();
            }
            let (start, end) = if anchor.char_index.0 < caret.char_index.0 {
                (anchor.char_index, caret.char_index)
            } else {
                (caret.char_index, anchor.char_index)
            };
            return vec![Span {
                node_id: caret.node_id,
                start,
                end,
            }];
        }
        let Some(ids) = self.text_between(&anchor.node_id, &caret.node_id) else {
            return Vec::new();
        };
        let forward = ids.first().is_some_and(|id| id == &anchor.node_id);
        let (head, tail) = if forward {
            (anchor, caret)
        } else {
            (caret, anchor)
        };
        ids.iter()
            .enumerate()
            .map(|(index, id)| {
                let len = self.body_chars(id);
                let start = if index == 0 {
                    head.char_index
                } else {
                    CharPos(0)
                };
                let end = if index + 1 == ids.len() {
                    tail.char_index
                } else {
                    CharPos(len)
                };
                Span {
                    node_id: id.clone(),
                    start,
                    end,
                }
            })
            .filter(|span| span.start.0 < span.end.0)
            .collect()
    }

    pub fn copy_selection(&mut self) -> Option<PasteClip> {
        let spans = self.selected_spans();
        if spans.is_empty() {
            return None;
        }
        let clip = if spans.len() == 1 && !self.covers_node(&spans[0]) {
            let span = &spans[0];
            let text = self.edited_text(&span.node_id)?;
            let start = byte_at_char(&text, span.start)?.0;
            let end = byte_at_char(&text, span.end)?.0;
            let node = find_in_trees(
                &self.package.root,
                &self.package.manifest.running_blocks,
                &span.node_id,
            )?;
            PasteClip::Inline {
                text: text[start..end].to_string(),
                modifiers: clip(&node.modifiers, start, end),
            }
        } else {
            let mut blocks = Vec::new();
            for span in &spans {
                let node = find_in_trees(
                    &self.package.root,
                    &self.package.manifest.running_blocks,
                    &span.node_id,
                )?;
                let text = self.edited_text(&span.node_id)?;
                let start = byte_at_char(&text, span.start)?.0;
                let end = byte_at_char(&text, span.end)?.0;
                blocks.push(BlockClip {
                    role: node.role.clone(),
                    variant: node.variant.clone(),
                    text: text[start..end].to_string(),
                    modifiers: clip(&node.modifiers, start, end),
                });
            }
            PasteClip::Blocks(blocks)
        };
        self.clipboard = Some(clip.clone());
        Some(clip)
    }

    pub fn paste(&mut self) -> Result<Caret, EditError> {
        let clip = self
            .clipboard
            .clone()
            .ok_or_else(|| EditError::Rejected("clipboard is empty".into()))?;
        match clip {
            PasteClip::Inline { text, modifiers } => self.paste_inline(&text, &modifiers),
            PasteClip::Blocks(blocks) => self.paste_blocks(&blocks),
        }
    }

    /// External text or a JSON object. `font-size`, `color`, and unknown
    /// modifier types are ignored. Word XML is not parsed.
    pub fn paste_external(&mut self, raw: &str) -> Result<Caret, EditError> {
        let (text, modifiers) = decode_external(raw);
        self.paste_inline(&text, &modifiers)
    }

    pub fn cut(&mut self) -> Result<(), EditError> {
        self.copy_selection();
        self.delete_selection()
    }

    pub fn select_all(&mut self) {
        let Some(caret) = self.caret.clone() else {
            return;
        };
        let run = self.text_run(&caret.node_id);
        let Some(first) = run.first() else {
            return;
        };
        let Some(last) = run.last() else {
            return;
        };
        let end = self.body_chars(last);
        self.anchor = Some(Caret {
            node_id: first.clone(),
            char_index: CharPos(0),
        });
        self.caret = Some(Caret {
            node_id: last.clone(),
            char_index: CharPos(end),
        });
    }

    /// Jump to the first node whose text or id contains `query`.
    pub fn find(&mut self, query: &str) -> Result<Caret, EditError> {
        let ids = search_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            query,
        );
        let id = ids
            .into_iter()
            .find(|id| self.edited_text(id).is_some())
            .ok_or_else(|| EditError::Rejected(format!("no match for '{query}'")))?;
        let text = self.edited_text(&id).unwrap_or_default();
        let query = nfc(query);
        let byte = text.find(&query).unwrap_or(0);
        let char_index = CharPos(text[..byte].chars().count());
        let caret = Caret {
            node_id: id,
            char_index,
        };
        self.place_caret(caret.clone(), false);
        Ok(caret)
    }

    pub(crate) fn delete_selection(&mut self) -> Result<(), EditError> {
        let spans = self.selected_spans();
        if spans.is_empty() {
            return Ok(());
        }
        for span in &spans {
            self.reject_math_typing(&span.node_id)?;
        }
        for span in spans.into_iter().rev() {
            let len = self.body_chars(&span.node_id);
            let whole = span.start.0 == 0 && span.end.0 >= len;
            let cell = self
                .siblings_of(&span.node_id)
                .is_some_and(|sibs| sibs.in_table);
            let code = self.is_code_block(&span.node_id);
            if whole && !cell && !code && self.siblings_of(&span.node_id).is_some() {
                self.remove_span_node(&span.node_id)?;
            } else {
                self.delete_span(&span.node_id, span.start, span.end)?;
            }
        }
        self.anchor = None;
        Ok(())
    }

    fn covers_node(&self, span: &Span) -> bool {
        let len = self.body_chars(&span.node_id);
        span.start.0 == 0 && span.end.0 >= len && len > 0
    }

    fn paste_inline(&mut self, text: &str, modifiers: &[Modifier]) -> Result<Caret, EditError> {
        if let Some(caret) = self.caret.clone() {
            self.reject_math_typing(&caret.node_id)?;
        }
        if self
            .caret
            .as_ref()
            .is_some_and(|caret| self.is_code_block(&caret.node_id))
        {
            return self.paste_into_code(text, modifiers);
        }
        self.drop_composition();
        self.delete_selection()?;
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let body = self
            .node_text(&caret.node_id)
            .ok_or_else(|| {
                EditError::Node(k2f_core::NodeEditError::UnknownId(caret.node_id.clone()))
            })?
            .to_string();
        let at = caret.byte_in(&body).ok_or_else(|| {
            EditError::Validation(format!(
                "char index {} is outside '{}'",
                caret.char_index, caret.node_id
            ))
        })?;
        let kept: Vec<Modifier> = modifiers
            .iter()
            .filter(|modifier| allowed(&modifier.mod_type))
            .cloned()
            .collect();
        let before = self.snap(&caret.node_id)?;
        let caret_before = self.caret.clone();
        let node = find_in_trees_mut(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            &caret.node_id,
        )
        .ok_or_else(|| {
            EditError::Node(k2f_core::NodeEditError::UnknownId(caret.node_id.clone()))
        })?;
        let NodeContent::Text(existing) = &node.content else {
            return Err(EditError::Node(k2f_core::NodeEditError::NotText(
                caret.node_id.clone(),
            )));
        };
        let mut next = existing.clone();
        next.insert_str(at.0, text);
        let mut mods = node.modifiers.clone();
        for modifier in &mut mods {
            if modifier.range[0] >= at.0 {
                modifier.range[0] += text.len();
                modifier.range[1] += text.len();
            } else if modifier.range[1] > at.0 {
                modifier.range[1] += text.len();
            }
        }
        mods.extend(shift_by(&kept, at.0));
        let pos = commit_text_modifiers(node, next, mods, at.0 + text.len())?;
        let caret = Caret {
            node_id: caret.node_id.clone(),
            char_index: pos.char_index,
        };
        self.anchor = None;
        self.caret = Some(caret.clone());
        if let Err(err) = self.apply_txn(&EditTxn::Text {
            node_id: caret.node_id.clone(),
        }) {
            self.restore(&before)?;
            self.caret = caret_before;
            self.apply_txn(&EditTxn::Text {
                node_id: before.node_id.clone(),
            })?;
            return Err(err);
        }
        let after = self.snap(&caret.node_id)?;
        self.undo
            .push(crate::txn::History::Text(crate::txn::Revision {
                node_id: caret.node_id.clone(),
                before_text: before.text,
                before_modifiers: before.modifiers,
                after_text: after.text,
                after_modifiers: after.modifiers,
                caret_before,
                caret_after: Some(caret.clone()),
            }));
        self.redo.clear();
        Ok(caret)
    }

    fn paste_one_block(
        &mut self,
        parent_id: &str,
        index: usize,
        block: &BlockClip,
        txns: &mut Vec<EditTxn>,
        last: &mut String,
    ) -> Result<(), EditError> {
        self.ensure_vocab(&block.role, block.variant.as_deref())?;
        let id = self.fresh_id(parent_id, "p")?;
        let mut node = paragraph(
            &id,
            &block.role,
            block.text.clone(),
            block
                .modifiers
                .iter()
                .filter(|modifier| allowed(&modifier.mod_type))
                .cloned()
                .collect(),
        );
        node.variant = block.variant.clone();
        k2f_core::apply_role(&mut node, &block.role, block.variant.as_deref());
        k2f_core::insert_child(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            parent_id,
            index,
            node,
        )?;
        txns.push(EditTxn::Role {
            node_id: id.clone(),
        });
        *last = id;
        Ok(())
    }

    fn paste_into_code(&mut self, text: &str, modifiers: &[Modifier]) -> Result<Caret, EditError> {
        if !modifiers.is_empty() {
            return Err(EditError::Rejected(
                "Code blocks do not take emphasis, links, or other formatting.".into(),
            ));
        }
        self.drop_composition();
        self.delete_selection()?;
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        if !self.is_code_block(&caret.node_id) {
            return Err(EditError::Rejected(
                "Cannot paste into a code block after the selection was removed.".into(),
            ));
        }
        let body = self.edited_text(&caret.node_id).ok_or_else(|| {
            EditError::Node(k2f_core::NodeEditError::UnknownId(caret.node_id.clone()))
        })?;
        let at = caret.byte_in(&body).ok_or_else(|| {
            EditError::Validation(format!(
                "char index {} is outside '{}'",
                caret.char_index, caret.node_id
            ))
        })?;
        self.insert_bytes(&caret.node_id, at, text)
    }

    fn paste_blocks(&mut self, blocks: &[BlockClip]) -> Result<Caret, EditError> {
        if self
            .caret
            .as_ref()
            .is_some_and(|caret| self.is_code_block(&caret.node_id))
        {
            return Err(EditError::Rejected(
                "Cannot paste blocks into a code block. The source stays one node.".into(),
            ));
        }
        self.drop_composition();
        self.delete_selection()?;
        let caret = self.caret.clone().ok_or(EditError::NoCaret)?;
        let sibs = self
            .siblings_of(&caret.node_id)
            .ok_or_else(|| EditError::Rejected("nowhere to paste".into()))?;
        if sibs.in_table {
            return Err(EditError::Rejected(
                "Cannot paste across a table cell.".into(),
            ));
        }
        let before = self.snap_tree();
        let caret_before = Some(caret.clone());
        let mut index = sibs.index + 1;
        let mut last = caret.node_id.clone();
        let mut txns = Vec::new();
        for block in blocks {
            if let Err(err) =
                self.paste_one_block(&sibs.parent_id, index, block, &mut txns, &mut last)
            {
                self.restore_snap(&before);
                self.caret = caret_before;
                return Err(err);
            }
            index += 1;
        }
        let len = self.body_chars(&last);
        self.anchor = None;
        self.caret = Some(Caret {
            node_id: last,
            char_index: CharPos(len),
        });
        self.record_tree(before, caret_before, &txns)?;
        self.caret.clone().ok_or(EditError::NoCaret)
    }

    fn remove_span_node(&mut self, id: &str) -> Result<(), EditError> {
        let before = self.snap_tree();
        let caret_before = self.caret.clone();
        let landing = self.siblings_of(id).and_then(|sibs| {
            if sibs.index > 0 {
                sibs.items.get(sibs.index - 1).map(|item| item.id.clone())
            } else {
                sibs.items.get(sibs.index + 1).map(|item| item.id.clone())
            }
        });
        let list = k2f_core::find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .and_then(|node| node.list_id.clone());
        let next = list
            .as_ref()
            .and_then(|list_id| crate::invalidate::next_list_item(&self.package.root, id, list_id));
        k2f_core::remove_node(
            &mut self.package.root,
            &mut self.package.manifest.running_blocks,
            id,
        )?;
        self.caret = landing.and_then(|id| {
            self.edited_text(&id).map(|text| Caret {
                node_id: id,
                char_index: CharPos(text.chars().count()),
            })
        });
        let mut txns = vec![EditTxn::Role {
            node_id: self.package.root.id.clone(),
        }];
        if let (Some(list_id), Some(from_id)) = (list, next) {
            txns.push(EditTxn::List { list_id, from_id });
        }
        self.record_tree(before, caret_before, &txns)
    }
}

fn decode_external(raw: &str) -> (String, Vec<Modifier>) {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return (raw.to_string(), Vec::new());
    };
    let Some(obj) = value.as_object() else {
        return (raw.to_string(), Vec::new());
    };
    let text = obj
        .get("text")
        .and_then(|item| item.as_str())
        .or_else(|| obj.get("value").and_then(|item| item.as_str()))
        .unwrap_or("")
        .to_string();
    let modifiers = obj
        .get("modifiers")
        .and_then(|item| item.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(modifier_from_json)
                .filter(|modifier| allowed(&modifier.mod_type))
                .collect()
        })
        .unwrap_or_default();
    (text, modifiers)
}

fn modifier_from_json(value: &Value) -> Option<Modifier> {
    let range = value.get("range")?.as_array()?;
    let start = range.first()?.as_u64()? as usize;
    let end = range.get(1)?.as_u64()? as usize;
    Some(Modifier {
        range: [start, end],
        mod_type: value.get("type")?.as_str()?.to_string(),
        intent: value
            .get("intent")
            .and_then(|item| item.as_str())
            .unwrap_or("")
            .to_string(),
    })
}
