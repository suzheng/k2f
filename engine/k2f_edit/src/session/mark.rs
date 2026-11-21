//! Caret and selection chrome, in page millipts. Not part of State A.

use k2f_core::{collect_boxes, CharPos, GeometryNode, GlyphPosition, LayoutResult, Pt};

use crate::caret::next_grapheme_char;
use crate::Caret;

/// Insertion bar at a grapheme boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaretMark {
    pub page: usize,
    pub x: Pt,
    pub y: Pt,
    pub height: Pt,
}

/// One glyph's advance box, for a selection or a pre-edit underline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphBox {
    pub page: usize,
    pub x: Pt,
    pub y: Pt,
    pub width: Pt,
    pub height: Pt,
}

struct Line {
    top: Pt,
    start: usize,
    end: usize,
}

/// Home and end character indexes of the visual line that owns `index`.
///
/// A boundary that is both the end of one line and the start of the next
/// belongs to the line that starts there.
pub fn line_edges(node: &GeometryNode, text: &str, index: CharPos) -> (CharPos, CharPos) {
    if text.contains('\n') {
        if let Some((start, end)) = crate::source_line::edges_at(text, index.0) {
            return (CharPos(start), CharPos(end));
        }
    }
    let lines = lines_of(node, text);
    if lines.is_empty() {
        return (CharPos(0), CharPos(text.chars().count()));
    }
    let index = index.0;
    if let Some(line) = lines.iter().find(|line| line.start == index) {
        return (CharPos(line.start), CharPos(line.end));
    }
    if let Some(line) = lines
        .iter()
        .find(|line| index > line.start && index < line.end)
    {
        return (CharPos(line.start), CharPos(line.end));
    }
    if let Some(line) = lines.iter().rev().find(|line| line.end == index) {
        return (CharPos(line.start), CharPos(line.end));
    }
    let last = lines.last().expect("lines");
    (CharPos(last.start), CharPos(last.end))
}

pub fn caret_mark(layout: &LayoutResult, text: &str, caret: &Caret) -> Option<CaretMark> {
    let (page, node) = fragment_for(layout, &caret.node_id, text, caret.char_index)?;
    let index = caret.char_index.0;
    let mut start: Option<(Pt, Pt)> = None;
    let mut end: Option<(Pt, Pt)> = None;
    for glyph in source_glyphs(node) {
        let cluster = glyph.cluster as usize;
        let left = Pt(node.x.0 + glyph.x_offset.0);
        let right = Pt(left.0 + glyph.x_advance.0);
        let top = Pt(node.y.0 + glyph.y_offset.0);
        if cluster == index && start.is_none() {
            start = Some((left, top));
        }
        let boundary = next_grapheme_char(text, CharPos(cluster)).0;
        if boundary == index {
            end = Some((right, top));
        }
    }
    if let Some((x, top)) = start.or(end) {
        return Some(CaretMark {
            page,
            x,
            y: top,
            height: line_height(node, top),
        });
    }
    if let Some(mark) = blank_line_mark(page, node, text, index) {
        return Some(mark);
    }
    Some(CaretMark {
        page,
        x: node.x,
        y: node.y,
        height: line_height(node, node.y),
    })
}

/// A trailing or middle `\n` has no glyph. The band is that source line.
fn blank_line_mark(
    page: usize,
    node: &GeometryNode,
    text: &str,
    index: usize,
) -> Option<CaretMark> {
    if !text.contains('\n') {
        return None;
    }
    let bands = crate::source_line::line_bands(node, text);
    let band = bands
        .iter()
        .find(|band| index >= band.start && index <= band.end)?;
    Some(CaretMark {
        page,
        x: crate::source_line::content_left(node),
        y: band.top,
        height: band.height,
    })
}

/// Glyphs whose cluster lies in `[start, end)`.
pub fn range_boxes(
    layout: &LayoutResult,
    node_id: &str,
    start: CharPos,
    end: CharPos,
) -> Vec<GlyphBox> {
    let (start, end) = if start.0 <= end.0 {
        (start.0, end.0)
    } else {
        (end.0, start.0)
    };
    if start == end {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (page, page_geo) in layout.pages.iter().enumerate() {
        let mut nodes = Vec::new();
        collect_boxes(&page_geo.root, node_id, &mut nodes);
        for node in nodes {
            for glyph in source_glyphs(node) {
                let cluster = glyph.cluster as usize;
                if cluster < start || cluster >= end {
                    continue;
                }
                let x = Pt(node.x.0 + glyph.x_offset.0);
                let y = Pt(node.y.0 + glyph.y_offset.0);
                out.push(GlyphBox {
                    page,
                    x,
                    y,
                    width: glyph.x_advance,
                    height: line_height(node, y),
                });
            }
        }
    }
    out
}

fn lines_of(node: &GeometryNode, text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for glyph in source_glyphs(node) {
        let top = Pt(node.y.0 + glyph.y_offset.0);
        let cluster = glyph.cluster as usize;
        let end = next_grapheme_char(text, CharPos(cluster)).0;
        if let Some(line) = lines.iter_mut().find(|line| line.top == top) {
            line.start = line.start.min(cluster);
            line.end = line.end.max(end);
        } else {
            lines.push(Line {
                top,
                start: cluster,
                end,
            });
        }
    }
    lines.sort_by_key(|line| line.top.0);
    lines
}

pub(crate) fn node_at<'a>(
    layout: &'a LayoutResult,
    id: &str,
    text: &str,
    index: CharPos,
) -> Option<&'a GeometryNode> {
    fragment_for(layout, id, text, index).map(|(_, node)| node)
}

fn fragment_for<'a>(
    layout: &'a LayoutResult,
    id: &str,
    text: &str,
    index: CharPos,
) -> Option<(usize, &'a GeometryNode)> {
    let mut fallback = None;
    let mut ending = None;
    for (page, page_geo) in layout.pages.iter().enumerate() {
        let mut nodes = Vec::new();
        collect_boxes(&page_geo.root, id, &mut nodes);
        for node in nodes {
            if fallback.is_none() {
                fallback = Some((page, node));
            }
            if source_glyphs(node).any(|glyph| glyph.cluster as usize == index.0) {
                return Some((page, node));
            }
            if ending.is_none() && ends_at(node, text, index.0) {
                ending = Some((page, node));
            }
        }
    }
    ending.or(fallback)
}

fn ends_at(node: &GeometryNode, text: &str, index: usize) -> bool {
    source_glyphs(node).any(|glyph| {
        let cluster = glyph.cluster as usize;
        let end = next_grapheme_char(text, CharPos(cluster)).0;
        index > cluster && index <= end
    })
}

fn source_glyphs(node: &GeometryNode) -> impl Iterator<Item = &GlyphPosition> {
    node.glyphs
        .iter()
        .filter(|glyph| glyph.cluster != GlyphPosition::CLUSTER_NOT_SOURCE && glyph.x_advance.0 > 0)
}

fn line_height(node: &GeometryNode, top: Pt) -> Pt {
    let mut tops: Vec<i128> = source_glyphs(node)
        .map(|glyph| node.y.0 + glyph.y_offset.0)
        .collect();
    tops.sort_unstable();
    tops.dedup();
    for pair in tops.windows(2) {
        if pair[0] == top.0 {
            return Pt(pair[1] - pair[0]);
        }
    }
    let height = node.y.0 + node.height.0 - top.0;
    if height > 0 {
        Pt(height)
    } else {
        Pt(12_000)
    }
}
