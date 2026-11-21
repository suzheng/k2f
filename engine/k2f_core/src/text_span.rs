//! Byte insert and delete inside one text node.
//!
//! `modifiers.range` stays a UTF-8 byte span on a char boundary. An edit shifts
//! spans, then NFC runs once. Spans that compose away are dropped.

use crate::nfc::nfc;
use crate::node_edit::{find_in_trees_mut, NodeEditError};
use crate::text_index::{BytePos, CharPos};
use crate::{Modifier, NodeContent, RunningBlockNode, SemanticNode};

/// Caret after a committed text edit. `byte` is a char boundary and
/// `char_index` counts chars in `text[..byte]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPos {
    pub byte: BytePos,
    pub char_index: CharPos,
}

impl TextPos {
    pub fn at(text: &str, byte: BytePos) -> Self {
        Self {
            byte,
            char_index: CharPos(text[..byte.0].chars().count()),
        }
    }
}

/// Insert `text` at byte `at` and NFC the node. Does not replace the whole string.
pub fn insert_text_bytes(
    root: &mut SemanticNode,
    running: &mut [RunningBlockNode],
    id: &str,
    at: BytePos,
    text: &str,
) -> Result<TextPos, NodeEditError> {
    let at = at.0;
    let node = text_node(root, running, id)?;
    let existing = read_body(node)?;
    require_boundary(id, &existing, at)?;
    if text.is_empty() {
        return Ok(TextPos::at(&existing, BytePos(at)));
    }
    let node = text_node_mut(root, running, id)?;
    splice_insert(node, at, text)?;
    renorm(node, at + text.len())
}

/// Same byte splice as [`insert_text_bytes`] without NFC.
/// Pre-edit uses this on a throwaway tree so State A stays unchanged.
pub fn insert_text_bytes_raw(
    root: &mut SemanticNode,
    running: &mut [RunningBlockNode],
    id: &str,
    at: BytePos,
    text: &str,
) -> Result<TextPos, NodeEditError> {
    let at = at.0;
    let node = text_node(root, running, id)?;
    let existing = read_body(node)?;
    require_boundary(id, &existing, at)?;
    if text.is_empty() {
        return Ok(TextPos::at(&existing, BytePos(at)));
    }
    let node = text_node_mut(root, running, id)?;
    splice_insert(node, at, text)?;
    let stored = read_body(node)?;
    Ok(TextPos::at(&stored, BytePos(at + text.len())))
}

/// Delete bytes `[start, end)` without NFC. Pre-edit uses this on a throwaway tree.
pub fn delete_text_bytes_raw(
    root: &mut SemanticNode,
    running: &mut [RunningBlockNode],
    id: &str,
    start: BytePos,
    end: BytePos,
) -> Result<TextPos, NodeEditError> {
    let start = start.0;
    let end = end.0;
    let node = text_node(root, running, id)?;
    let existing = read_body(node)?;
    require_range(id, &existing, start, end)?;
    if start == end {
        return Ok(TextPos::at(&existing, BytePos(start)));
    }
    let node = text_node_mut(root, running, id)?;
    splice_delete(node, start, end)?;
    let stored = read_body(node)?;
    Ok(TextPos::at(&stored, BytePos(start)))
}

/// Delete bytes `[start, end)` and NFC the node.
pub fn delete_text_bytes(
    root: &mut SemanticNode,
    running: &mut [RunningBlockNode],
    id: &str,
    start: BytePos,
    end: BytePos,
) -> Result<TextPos, NodeEditError> {
    let start = start.0;
    let end = end.0;
    let node = text_node(root, running, id)?;
    let existing = read_body(node)?;
    require_range(id, &existing, start, end)?;
    if start == end {
        return Ok(TextPos::at(&existing, BytePos(start)));
    }
    let node = text_node_mut(root, running, id)?;
    splice_delete(node, start, end)?;
    renorm(node, start)
}

fn text_node<'a>(
    root: &'a SemanticNode,
    running: &'a [RunningBlockNode],
    id: &str,
) -> Result<&'a SemanticNode, NodeEditError> {
    crate::node_edit::find_in_trees(root, running, id)
        .ok_or_else(|| NodeEditError::UnknownId(id.into()))
}

fn text_node_mut<'a>(
    root: &'a mut SemanticNode,
    running: &'a mut [RunningBlockNode],
    id: &str,
) -> Result<&'a mut SemanticNode, NodeEditError> {
    find_in_trees_mut(root, running, id).ok_or_else(|| NodeEditError::UnknownId(id.into()))
}

/// Canonical source. A `Lines` code block is joined on newline, not a second tree.
fn read_body(node: &SemanticNode) -> Result<String, NodeEditError> {
    match &node.content {
        NodeContent::Text(text) => Ok(text.clone()),
        NodeContent::CodeBlock(value) => Ok(value.to_canonical_text().into_owned()),
        _ => Err(NodeEditError::NotText(node.id.clone())),
    }
}

/// Write `text` back in the variant already on the node. `Lines` stays an array.
fn write_body(node: &mut SemanticNode, text: String) -> Result<(), NodeEditError> {
    match &mut node.content {
        NodeContent::Text(slot) => {
            *slot = text;
            Ok(())
        }
        NodeContent::CodeBlock(value) => {
            value.write_canonical(&text);
            Ok(())
        }
        _ => Err(NodeEditError::NotText(node.id.clone())),
    }
}

fn require_boundary(id: &str, text: &str, byte: usize) -> Result<(), NodeEditError> {
    if byte > text.len() {
        return Err(NodeEditError::ByteRange {
            id: id.into(),
            start: byte,
            end: byte,
            len: text.len(),
        });
    }
    if !text.is_char_boundary(byte) {
        return Err(NodeEditError::NotCharBoundary {
            id: id.into(),
            byte,
        });
    }
    Ok(())
}

fn require_range(id: &str, text: &str, start: usize, end: usize) -> Result<(), NodeEditError> {
    if start > end || end > text.len() {
        return Err(NodeEditError::ByteRange {
            id: id.into(),
            start,
            end,
            len: text.len(),
        });
    }
    require_boundary(id, text, start)?;
    require_boundary(id, text, end)
}

fn splice_insert(node: &mut SemanticNode, at: usize, text: &str) -> Result<(), NodeEditError> {
    let delta = text.len();
    for modifier in &mut node.modifiers {
        modifier.range = shift_insert(modifier.range, at, delta);
    }
    let mut body = read_body(node)?;
    body.insert_str(at, text);
    write_body(node, body)
}

fn splice_delete(node: &mut SemanticNode, start: usize, end: usize) -> Result<(), NodeEditError> {
    let mut next = Vec::with_capacity(node.modifiers.len());
    for modifier in node.modifiers.drain(..) {
        if let Some(range) = shift_delete(modifier.range, start, end) {
            next.push(Modifier { range, ..modifier });
        }
    }
    node.modifiers = next;
    let mut body = read_body(node)?;
    body.replace_range(start..end, "");
    write_body(node, body)
}

/// Left of `at`: unchanged. Right of `at`: shift by `delta`. Inside: extend `end`.
fn shift_insert(range: [usize; 2], at: usize, delta: usize) -> [usize; 2] {
    let [start, end] = range;
    if end <= at {
        [start, end]
    } else if start >= at {
        [start + delta, end + delta]
    } else {
        [start, end + delta]
    }
}

/// Delete `[del_start, del_end)`. A span that becomes empty is `None`.
fn shift_delete(range: [usize; 2], del_start: usize, del_end: usize) -> Option<[usize; 2]> {
    let [start, end] = range;
    let deleted = del_end - del_start;
    if end <= del_start {
        return Some([start, end]);
    }
    if start >= del_end {
        return Some([start - deleted, end - deleted]);
    }
    let new_start = if start < del_start { start } else { del_start };
    let new_end = if end > del_end {
        end - deleted
    } else {
        del_start
    };
    if new_start < new_end {
        Some([new_start, new_end])
    } else {
        None
    }
}

/// Replace a text node's string and modifiers, then NFC once.
///
/// `raw` and `modifiers` share byte offsets. Ranges that NFC composes away
/// are dropped, same as an insert or delete.
pub fn commit_text_modifiers(
    node: &mut SemanticNode,
    raw: String,
    modifiers: Vec<Modifier>,
    caret_byte: usize,
) -> Result<TextPos, NodeEditError> {
    if !matches!(node.content, NodeContent::Text(_)) {
        return Err(NodeEditError::NotText(node.id.clone()));
    }
    node.modifiers = modifiers;
    if let NodeContent::Text(slot) = &mut node.content {
        *slot = raw;
    }
    renorm(node, caret_byte)
}

fn renorm(node: &mut SemanticNode, caret_byte: usize) -> Result<TextPos, NodeEditError> {
    let raw = read_body(node)?;
    let normalized = nfc(&raw);
    let caret_byte = caret_byte.min(raw.len());
    if normalized == raw {
        return Ok(TextPos::at(&raw, BytePos(caret_byte)));
    }
    let caret = map_boundary(&raw, caret_byte, &normalized, true);
    let mut kept = Vec::with_capacity(node.modifiers.len());
    for modifier in node.modifiers.drain(..) {
        let start = map_boundary(&raw, modifier.range[0], &normalized, false);
        let end = map_boundary(&raw, modifier.range[1], &normalized, true);
        if start < end
            && normalized.is_char_boundary(start)
            && normalized.is_char_boundary(end)
            && end <= normalized.len()
        {
            kept.push(Modifier {
                range: [start, end],
                ..modifier
            });
        }
    }
    node.modifiers = kept;
    write_body(node, normalized.clone())?;
    Ok(TextPos::at(&normalized, BytePos(caret)))
}

/// Map a char boundary in `raw` onto `nfc(raw)`.
///
/// A boundary that NFC composes away snaps backward for a range start and
/// forward for a range end or a caret, so the span still covers the base
/// character and the caret stays after the inserted text.
fn map_boundary(raw: &str, boundary: usize, normalized: &str, snap_forward: bool) -> usize {
    if let Some(mapped) = stable_boundary(raw, boundary, normalized) {
        return mapped;
    }
    let mut cursor = boundary;
    if snap_forward {
        while cursor < raw.len() {
            cursor = next_boundary(raw, cursor);
            if let Some(mapped) = stable_boundary(raw, cursor, normalized) {
                return mapped;
            }
        }
        return normalized.len();
    }
    while cursor > 0 {
        cursor = prev_boundary(raw, cursor);
        if let Some(mapped) = stable_boundary(raw, cursor, normalized) {
            return mapped;
        }
    }
    0
}

fn stable_boundary(raw: &str, boundary: usize, normalized: &str) -> Option<usize> {
    if boundary > raw.len() || !raw.is_char_boundary(boundary) {
        return None;
    }
    let prefix = nfc(&raw[..boundary]);
    normalized.starts_with(&prefix).then_some(prefix.len())
}

fn next_boundary(text: &str, byte: usize) -> usize {
    text[byte..]
        .chars()
        .next()
        .map(|ch| byte + ch.len_utf8())
        .unwrap_or(text.len())
}

fn prev_boundary(text: &str, byte: usize) -> usize {
    let mut prev = 0;
    for (index, _) in text.char_indices() {
        if index >= byte {
            break;
        }
        prev = index;
    }
    prev
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_index::{BytePos, CharPos};
    use crate::SemanticNode;

    fn b(n: usize) -> BytePos {
        BytePos(n)
    }

    fn text_node(body: &str, range: [usize; 2]) -> SemanticNode {
        SemanticNode {
            id: "p".into(),
            role: "body".into(),
            content: NodeContent::Text(body.into()),
            modifiers: vec![Modifier {
                range,
                mod_type: "emphasis".into(),
                intent: "strong".into(),
            }],
            ..Default::default()
        }
    }

    fn text(node: &SemanticNode) -> &str {
        match &node.content {
            NodeContent::Text(value) => value,
            _ => panic!("not text"),
        }
    }

    fn insert(node: &mut SemanticNode, at: usize, value: &str) -> TextPos {
        insert_text_bytes(node, &mut [], "p", b(at), value).unwrap()
    }

    #[test]
    fn emphasis_shifts_left_inside_and_right_of_the_edit() {
        let mut left = text_node("Hello", [1, 4]);
        insert(&mut left, 0, "X");
        assert_eq!(text(&left), "XHello");
        assert_eq!(left.modifiers[0].range, [2, 5]);

        let mut inside = text_node("Hello", [1, 4]);
        insert(&mut inside, 2, "X");
        assert_eq!(text(&inside), "HeXllo");
        assert_eq!(inside.modifiers[0].range, [1, 5]);

        let mut at_start = text_node("Hello", [1, 4]);
        insert(&mut at_start, 1, "X");
        assert_eq!(text(&at_start), "HXello");
        assert_eq!(at_start.modifiers[0].range, [2, 5]);

        let mut at_end = text_node("Hello", [1, 4]);
        insert(&mut at_end, 4, "X");
        assert_eq!(text(&at_end), "HellXo");
        assert_eq!(at_end.modifiers[0].range, [1, 4]);
    }

    #[test]
    fn delete_left_and_right_of_emphasis_keeps_the_span() {
        let mut left = text_node("Hello", [1, 4]);
        delete_text_bytes(&mut left, &mut [], "p", b(0), b(1)).unwrap();
        assert_eq!(text(&left), "ello");
        assert_eq!(left.modifiers[0].range, [0, 3]);

        let mut right = text_node("Hello", [1, 4]);
        delete_text_bytes(&mut right, &mut [], "p", b(4), b(5)).unwrap();
        assert_eq!(text(&right), "Hell");
        assert_eq!(right.modifiers[0].range, [1, 4]);
    }

    #[test]
    fn delete_overlapping_either_end_trims_the_span() {
        let mut head = text_node("Hello", [1, 4]);
        delete_text_bytes(&mut head, &mut [], "p", b(0), b(2)).unwrap();
        assert_eq!(text(&head), "llo");
        assert_eq!(head.modifiers[0].range, [0, 2]);

        let mut tail = text_node("Hello", [1, 4]);
        delete_text_bytes(&mut tail, &mut [], "p", b(3), b(5)).unwrap();
        assert_eq!(text(&tail), "Hel");
        assert_eq!(tail.modifiers[0].range, [1, 3]);
    }

    #[test]
    fn hangul_composition_maps_the_span_and_the_caret() {
        let mut node = text_node("\u{1100}", [0, 3]);
        let pos = insert(&mut node, 3, "\u{1161}");
        let body = text(&node);
        assert_eq!(body, "\u{AC00}");
        assert_eq!(node.modifiers[0].range, [0, body.len()]);
        assert_eq!(pos.byte, BytePos(body.len()));
        assert_eq!(pos.char_index, CharPos(1));
        assert!(body.is_char_boundary(pos.byte.0));
    }

    #[test]
    fn composing_insert_keeps_the_following_modifier() {
        let mut node = text_node("cafe!", [3, 4]);
        node.modifiers.push(Modifier {
            range: [4, 5],
            mod_type: "underline".into(),
            intent: "x".into(),
        });
        insert(&mut node, 4, "\u{0301}");
        let body = text(&node);
        assert_eq!(body, "caf\u{00e9}!");
        assert_eq!(node.modifiers[0].range, [3, 5]);
        assert_eq!(node.modifiers[1].range, [5, 6]);
        assert_eq!(node.modifiers[1].mod_type, "underline");
        assert!(body.is_char_boundary(5));
    }

    #[test]
    fn delete_trims_emphasis_and_drops_an_empty_span() {
        let mut trimmed = text_node("Hello", [1, 4]);
        delete_text_bytes(&mut trimmed, &mut [], "p", b(2), b(3)).unwrap();
        assert_eq!(text(&trimmed), "Helo");
        assert_eq!(trimmed.modifiers[0].range, [1, 3]);

        let mut emptied = text_node("Hello", [1, 4]);
        delete_text_bytes(&mut emptied, &mut [], "p", b(1), b(4)).unwrap();
        assert_eq!(text(&emptied), "Ho");
        assert!(emptied.modifiers.is_empty());
    }

    #[test]
    fn ranges_stay_on_char_boundaries() {
        let mut node = text_node("ab", [0, 2]);
        insert(&mut node, 1, "字");
        assert_eq!(text(&node), "a字b");
        let [start, end] = node.modifiers[0].range;
        let body = text(&node);
        assert!(body.is_char_boundary(start) && body.is_char_boundary(end));
        assert_eq!([start, end], [0, body.len()]);
    }

    #[test]
    fn combining_mark_commits_as_nfc_and_keeps_the_caret_aligned() {
        let mut node = text_node("cafe", [3, 4]);
        let pos = insert(&mut node, 4, "\u{0301}");
        let body = text(&node);
        assert_eq!(body, "caf\u{00e9}");
        assert_eq!(node.modifiers[0].range, [3, body.len()]);
        assert!(body.is_char_boundary(pos.byte.0));
        assert_eq!(pos.char_index, CharPos(body[..pos.byte.0].chars().count()));
        assert_eq!(pos.char_index, CharPos(body.chars().count()));
        assert_eq!(pos.byte, BytePos(body.len()));
    }

    #[test]
    fn mid_codepoint_insert_is_rejected() {
        let mut node = text_node("caf\u{00e9}", [0, 3]);
        let err = insert_text_bytes(&mut node, &mut [], "p", b(4), "x").unwrap_err();
        assert!(matches!(
            err,
            NodeEditError::NotCharBoundary { byte: 4, .. }
        ));
        assert_eq!(text(&node), "caf\u{00e9}");
        assert_eq!(node.modifiers[0].range, [0, 3]);
    }

    #[test]
    fn raw_insert_does_not_compose() {
        let mut node = text_node("cafe", [3, 4]);
        insert_text_bytes_raw(&mut node, &mut [], "p", b(4), "\u{0301}").unwrap();
        assert_eq!(text(&node), "cafe\u{0301}");
    }

    #[test]
    fn raw_delete_does_not_compose() {
        let mut node = text_node("e\u{0301}x", [0, 1]);
        delete_text_bytes_raw(&mut node, &mut [], "p", b(3), b(4)).unwrap();
        assert_eq!(text(&node), "e\u{0301}");
        assert_eq!(node.modifiers[0].range, [0, 1]);
    }
}
