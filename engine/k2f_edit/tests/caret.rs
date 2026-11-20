mod common;

use common::{chinese_package, letter_package};
use k2f_core::{hit_char_range, GeometryNode, GlyphPosition, Pt};
use k2f_edit::{caret_from_point, BytePos, CharPos, EditSession};

fn glyph(cluster: u32, x: i128, advance: i128) -> GlyphPosition {
    GlyphPosition {
        glyph_id: 1,
        cluster,
        x_offset: Pt(x),
        y_offset: Pt(0),
        x_advance: Pt(advance),
        y_advance: Pt(0),
    }
}

fn node(glyphs: Vec<GlyphPosition>) -> GeometryNode {
    GeometryNode {
        id: "body".into(),
        x: Pt(0),
        y: Pt(0),
        width: Pt(200),
        height: Pt(20),
        glyphs,
        text_runs: vec![],
        fill_rects: vec![],
        children: vec![],
    }
}

#[test]
fn right_half_lands_on_the_next_grapheme_not_the_next_scalar() {
    let text = "e\u{0301}x";
    let geo = node(vec![glyph(0, 0, 100), glyph(2, 100, 100)]);

    let left = caret_from_point(&geo, text, Pt(10), Pt(10)).unwrap();
    assert_eq!(left.char_index, CharPos(0));
    assert_eq!(left.node_id, "body");

    let right = caret_from_point(&geo, text, Pt(60), Pt(10)).unwrap();
    assert_eq!(
        right.char_index,
        CharPos(2),
        "right half skips the combining mark"
    );

    let midpoint = caret_from_point(&geo, text, Pt(50), Pt(10)).unwrap();
    assert_eq!(midpoint.char_index, CharPos(2));

    assert_eq!(hit_char_range(&geo, Pt(60), Pt(10)), Some([0, 1]));
    assert_eq!(
        caret_from_point(&geo, text, Pt(160), Pt(10))
            .unwrap()
            .char_index,
        CharPos(3)
    );
}

fn find_node<'a>(node: &'a GeometryNode, id: &str) -> Option<&'a GeometryNode> {
    if node.id == id {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_node(child, id))
}

#[test]
fn letter_halves_use_real_glyph_origins() {
    let session = EditSession::open(letter_package()).unwrap();
    let text = session.node_text("p1").unwrap();
    let geo = session
        .geometry()
        .pages
        .iter()
        .find_map(|page| find_node(&page.root, "p1"))
        .expect("p1");
    let glyph = geo
        .glyphs
        .iter()
        .find(|glyph| glyph.x_advance.0 > 0 && glyph.cluster == 0)
        .expect("first cluster");
    let left = geo.x + glyph.x_offset;
    let mid = left + glyph.x_advance / 2;
    let y = geo.y + glyph.y_offset;
    let hit = caret_from_point(geo, text, left, y).unwrap();
    assert_eq!(hit.node_id, "p1");
    assert_eq!(hit.char_index, CharPos(0));
    let right = caret_from_point(geo, text, mid, y).unwrap();
    assert_eq!(right.char_index, CharPos(1));
    assert_eq!(hit_char_range(geo, mid, y), Some([0, 1]));
}

#[test]
fn chinese_right_half_is_the_next_scalar_not_the_next_byte() {
    let session = EditSession::open(chinese_package()).unwrap();
    let text = session.node_text("body").unwrap();
    assert!(text.starts_with('正'));
    let geo = session
        .geometry()
        .pages
        .iter()
        .find_map(|page| find_node(&page.root, "body"))
        .expect("body");
    let glyph = geo
        .glyphs
        .iter()
        .find(|glyph| glyph.x_advance.0 > 0 && glyph.cluster == 0)
        .expect("first cluster");
    let left = geo.x + glyph.x_offset;
    let mid = left + glyph.x_advance / 2;
    let y = geo.y + glyph.y_offset;
    let hit = caret_from_point(geo, text, left, y).unwrap();
    assert_eq!(hit.char_index, CharPos(0));
    assert_eq!(hit.byte_in(text), Some(BytePos(0)));
    let right = caret_from_point(geo, text, mid, y).unwrap();
    assert_eq!(right.char_index, CharPos(1));
    let byte = right.byte_in(text).unwrap();
    assert_eq!(byte, BytePos('正'.len_utf8()));
    assert_ne!(right.char_index.0, byte.0);
    assert!(text.is_char_boundary(byte.0));
    assert_eq!(hit_char_range(geo, mid, y), Some([0, 1]));
}
