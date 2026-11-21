use k2f_core::{
    box_contains, byte_at_char, hit_decorative, hit_glyph, BytePos, CharPos, GeometryNode,
    GlyphPosition, Pt,
};

use crate::source_line::{band_at_y, line_bands, LineBand};
use unicode_segmentation::UnicodeSegmentation;

/// Insertion point in one text node. `char_index` counts Unicode scalars,
/// matching `GlyphPosition.cluster`. It is not a byte offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caret {
    pub node_id: String,
    pub char_index: CharPos,
}

impl Caret {
    /// Byte offset of this caret in `text`, when `char_index` is in range.
    pub fn byte_in(&self, text: &str) -> Option<BytePos> {
        byte_at_char(text, self.char_index)
    }
}

/// Char index after the grapheme that contains `cluster`.
pub(crate) fn next_grapheme_char(text: &str, cluster: CharPos) -> CharPos {
    let mut index = 0;
    for grapheme in text.graphemes(true) {
        let next = index + grapheme.chars().count();
        if cluster.0 < next {
            return CharPos(next);
        }
        index = next;
    }
    CharPos(index)
}

/// Left half of the hit glyph lands on `cluster`. Right half, including the
/// midpoint, lands on the next grapheme boundary. `hit_char_range` is unchanged
/// and still reports the character span.
pub fn caret_from_point(node: &GeometryNode, text: &str, x: Pt, y: Pt) -> Option<Caret> {
    let glyph = hit_glyph(node, x, y)?;
    if glyph.cluster == GlyphPosition::CLUSTER_NOT_SOURCE {
        return None;
    }
    let left = node.x + glyph.x_offset;
    let mid = left + glyph.x_advance / 2;
    let cluster = CharPos(glyph.cluster as usize);
    let char_index = if x < mid {
        cluster
    } else {
        next_grapheme_char(text, cluster)
    };
    Some(Caret {
        node_id: node.id.clone(),
        char_index,
    })
}

/// Caret in `boxes` of one id on the clicked page.
///
/// A source glyph uses the left or right half. A box with no source glyph
/// takes character 0. Padding, which misses every glyph, snaps `x` to the
/// nearest grapheme boundary. A decorative glyph is not an insertion point.
pub fn caret_in_boxes(boxes: &[&GeometryNode], text: &str, x: Pt, y: Pt) -> Option<Caret> {
    let node = boxes
        .iter()
        .copied()
        .find(|node| box_contains(node, x, y))?;
    if text.contains('\n') {
        if hit_decorative(node, x, y) {
            return None;
        }
        let bands = line_bands(node, text);
        let band = band_at_y(node, &bands, y)?;
        return Some(Caret {
            node_id: node.id.clone(),
            char_index: index_on_band(node, text, band, x),
        });
    }
    if let Some(caret) = caret_from_point(node, text, x, y) {
        return Some(caret);
    }
    if hit_decorative(node, x, y) {
        return None;
    }
    Some(Caret {
        node_id: node.id.clone(),
        char_index: nearest_boundary(node, text, x),
    })
}

/// `x` on one hard line. A blank line has a single index.
fn index_on_band(node: &GeometryNode, text: &str, band: &LineBand, x: Pt) -> CharPos {
    let glyphs: Vec<&GlyphPosition> = node
        .glyphs
        .iter()
        .filter(|glyph| {
            glyph.cluster != GlyphPosition::CLUSTER_NOT_SOURCE
                && glyph.x_advance.0 > 0
                && (glyph.cluster as usize) >= band.start
                && (glyph.cluster as usize) < band.end
        })
        .collect();
    if glyphs.is_empty() {
        return CharPos(band.start);
    }
    for glyph in glyphs.iter().rev() {
        let left = node.x + glyph.x_offset;
        let right = left + glyph.x_advance;
        if x >= left && x < right {
            let mid = left + glyph.x_advance / 2;
            let cluster = CharPos(glyph.cluster as usize);
            return if x < mid {
                cluster
            } else {
                next_grapheme_char(text, cluster)
            };
        }
    }
    let mut best: Option<(i128, usize)> = None;
    for glyph in &glyphs {
        let left = node.x.0 + glyph.x_offset.0;
        let right = left + glyph.x_advance.0;
        let start = glyph.cluster as usize;
        let end = next_grapheme_char(text, CharPos(start)).0;
        for (edge, index) in [(left, start), (right, end)] {
            let dist = (x.0 - edge).abs();
            let closer = match best {
                None => true,
                Some((prev, at)) => dist < prev || (dist == prev && index < at),
            };
            if closer {
                best = Some((dist, index));
            }
        }
    }
    CharPos(best.map(|(_, index)| index).unwrap_or(band.start))
}

/// Nearest source-glyph edge in `x`. An empty box is character 0.
fn nearest_boundary(node: &GeometryNode, text: &str, x: Pt) -> CharPos {
    let mut best: Option<(i128, usize)> = None;
    for glyph in &node.glyphs {
        if glyph.cluster == GlyphPosition::CLUSTER_NOT_SOURCE || glyph.x_advance.0 <= 0 {
            continue;
        }
        let left = node.x.0 + glyph.x_offset.0;
        let right = left + glyph.x_advance.0;
        let start = glyph.cluster as usize;
        let end = next_grapheme_char(text, CharPos(start)).0;
        for (edge, index) in [(left, start), (right, end)] {
            let dist = (x.0 - edge).abs();
            let closer = match best {
                None => true,
                Some((prev, at)) => dist < prev || (dist == prev && index < at),
            };
            if closer {
                best = Some((dist, index));
            }
        }
    }
    CharPos(best.map(|(_, index)| index).unwrap_or(0))
}
