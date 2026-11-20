use k2f_core::{byte_at_char, hit_glyph, BytePos, CharPos, GeometryNode, GlyphPosition, Pt};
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
