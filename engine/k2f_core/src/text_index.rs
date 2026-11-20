//! Two indexes into a text node. They are not interchangeable.
//!
//! `modifiers.range` stores [`BytePos`] as a plain integer pair on a char
//! boundary. [`CharPos`] is `GlyphPosition.cluster` and `Selection.char_range`.
//! Grapheme steps stay in the editor; they are neither of these numbers.

use std::fmt;

/// UTF-8 byte offset. A valid position is a `str::is_char_boundary`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct BytePos(pub usize);

/// Unicode scalar index, not a byte offset and not a grapheme index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CharPos(pub usize);

impl fmt::Display for BytePos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Display for CharPos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Byte offset of scalar `index`, or `None` when `index` is past the end.
/// The end itself (`index == chars`) is the byte length.
pub fn byte_at_char(text: &str, index: CharPos) -> Option<BytePos> {
    if index.0 == 0 {
        return Some(BytePos(0));
    }
    text.char_indices()
        .nth(index.0)
        .map(|(byte, _)| BytePos(byte))
        .or_else(|| (text.chars().count() == index.0).then_some(BytePos(text.len())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_index_is_not_the_byte_offset_of_a_cjk_character() {
        let text = "正文";
        let second = byte_at_char(text, CharPos(1)).unwrap();
        assert_eq!(second, BytePos('正'.len_utf8()));
        assert_ne!(second.0, 1);
        assert!(text.is_char_boundary(second.0));
        assert_eq!(byte_at_char(text, CharPos(2)), Some(BytePos(text.len())));
        assert_eq!(byte_at_char(text, CharPos(3)), None);
    }
}
