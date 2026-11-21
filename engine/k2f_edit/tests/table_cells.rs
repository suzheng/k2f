//! Inline table cells: type, hit empty boxes and padding, keep the cell whole.

mod common;

use common::{compile_like, doc, manifest, package_with, para, roboto, THEME};
use k2f_core::{
    collect_boxes, find_node, for_each_node, hit_glyph, BytePos, CharPos, GeometryNode,
    GlyphPosition, GridTrack, Modifier, NodeContent, PageConfig, Pt, SemanticNode, TableDataSource,
    TableSpec,
};
use k2f_edit::{caret_in_boxes, dirty_range, Caret, DirtyRange, EditSession, EditTxn};

fn padded_theme() -> String {
    THEME.replacen(
        "\"table\":",
        "\"cell\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\", \"box_decoration\": { \"padding_pt\": 8000 } }, \"table\":",
        1,
    )
}

fn cell(id: &str, text: &str) -> SemanticNode {
    let mut node = para(id, text);
    node.role = "cell".into();
    node
}

fn emphasized(id: &str, text: &str) -> SemanticNode {
    let mut node = cell(id, text);
    node.modifiers.push(Modifier {
        range: [0, text.len()],
        mod_type: "emphasis".into(),
        intent: "strong".into(),
    });
    node
}

fn table(id: &str, header_rows: usize, rows: Vec<Vec<SemanticNode>>) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "table".into(),
        content: NodeContent::Table(TableSpec {
            column_widths: vec![GridTrack::Fr { fr: 1 }, GridTrack::Fr { fr: 1 }],
            header_rows,
            gap: 4_000,
            row_gap: None,
            column_gap: None,
            data: TableDataSource::Inline { rows },
        }),
        ..Default::default()
    }
}

fn inline_package() -> k2f_package::Package {
    package_with(
        manifest(
            "cells",
            common::page(420_000, 842_000),
            doc(vec![table(
                "sheet",
                0,
                vec![
                    vec![emphasized("word", "Item"), cell("blank", "")],
                    vec![cell("gaps", "   "), cell("tail", "ok")],
                ],
            )]),
        ),
        &padded_theme(),
        roboto(),
    )
}

fn header_package() -> k2f_package::Package {
    // One header row plus one body row fits. A second body row starts the next page
    // and repeats `head`, so the same id is painted twice.
    let page = PageConfig {
        width: Pt(400_000),
        height: Pt(85_000),
        margin: [Pt(0); 4],
    };
    package_with(
        manifest(
            "heads",
            page,
            doc(vec![table(
                "sheet",
                1,
                vec![
                    vec![cell("head", "Head"), cell("side", "Side")],
                    vec![cell("r1", "One"), cell("s1", "A")],
                    vec![cell("r2", "Two"), cell("s2", "B")],
                ],
            )]),
        ),
        &padded_theme(),
        roboto(),
    )
}

fn open_inline() -> EditSession {
    EditSession::open(inline_package()).expect("inline table")
}

fn assert_matches(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
}

fn range_of(session: &EditSession, id: &str) -> [usize; 2] {
    let node = find_node(&session.package().root, id).unwrap_or_else(|| panic!("missing {id}"));
    assert_eq!(node.modifiers.len(), 1);
    assert_eq!(node.modifiers[0].mod_type, "emphasis");
    assert_eq!(node.modifiers[0].intent, "strong");
    let range = node.modifiers[0].range;
    let text = session.node_text(id).unwrap();
    assert!(text.is_char_boundary(range[0]), "{range:?} in {text:?}");
    assert!(text.is_char_boundary(range[1]), "{range:?} in {text:?}");
    range
}

fn node_count(session: &EditSession) -> usize {
    let mut n = 0;
    for_each_node(&session.package().root, &mut |_| n += 1);
    n
}

fn place(session: &mut EditSession, id: &str, index: usize) {
    session.place_caret(
        Caret {
            node_id: id.into(),
            char_index: CharPos(index),
        },
        false,
    );
}

fn boxes_on<'a>(session: &'a EditSession, page: usize, id: &str) -> Vec<&'a GeometryNode> {
    let mut nodes = Vec::new();
    collect_boxes(&session.geometry().pages[page].root, id, &mut nodes);
    nodes
}

fn geo<'a>(session: &'a EditSession, id: &str) -> &'a GeometryNode {
    boxes_on(session, 0, id)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("missing {id}"))
}

#[test]
fn inline_cell_insert_and_backspace_shift_modifiers_and_match_compile() {
    let mut session = open_inline();
    let e = "é";
    assert_eq!(e.len(), 2);

    session.insert_bytes("word", BytePos(0), e).unwrap();
    assert_eq!(session.node_text("word"), Some("éItem"));
    assert_eq!(
        range_of(&session, "word"),
        [2, 6],
        "right of the caret shifts by Δ"
    );
    session.undo().unwrap();

    session.insert_bytes("word", BytePos(4), e).unwrap();
    assert_eq!(session.node_text("word"), Some("Itemé"));
    assert_eq!(
        range_of(&session, "word"),
        [0, 4],
        "a range left of the caret stays"
    );
    session.undo().unwrap();

    session.insert_bytes("word", BytePos(2), e).unwrap();
    assert_eq!(session.node_text("word"), Some("Itéem"));
    assert_eq!(
        range_of(&session, "word"),
        [0, 6],
        "a caret inside the range extends end"
    );
    let ids = match dirty_range(
        &session.package().root,
        &EditTxn::Text {
            node_id: "word".into(),
        },
    ) {
        DirtyRange::Nodes(ids) => ids,
        DirtyRange::Skip => panic!("a cell edit must dirty the table"),
    };
    assert!(ids.iter().any(|id| id == "sheet"));
    assert!(ids.iter().any(|id| id == "word"));
    assert!(
        ids.len() > 1,
        "the dirty set is the table, not only the cell: {ids:?}"
    );
    assert_matches(&session);
    session.undo().unwrap();

    place(&mut session, "word", 4);
    for _ in 0..4 {
        session.backspace().unwrap();
    }
    assert_eq!(session.node_text("word"), Some(""));
    let word = find_node(&session.package().root, "word").unwrap();
    assert!(word.modifiers.is_empty(), "an emptied range is dropped");
    assert_matches(&session);
}

#[test]
fn empty_padding_and_whitespace_cells_place_a_caret() {
    let mut session = open_inline();
    let word = geo(&session, "word");
    let glyph = word
        .glyphs
        .iter()
        .find(|glyph| glyph.cluster == 0 && glyph.x_advance.0 > 0)
        .expect("Item has a glyph");
    assert!(
        glyph.x_offset.0 >= 8_000,
        "cell padding sits left of the glyphs"
    );
    let y = word.y + glyph.y_offset + Pt(1);
    let left_pad = word.x + Pt(500);
    assert!(hit_glyph(word, left_pad, y).is_none());
    let hit = caret_in_boxes(&boxes_on(&session, 0, "word"), "Item", left_pad, y).unwrap();
    assert_eq!(hit.node_id, "word");
    assert_eq!(hit.char_index, CharPos(0));
    place(&mut session, &hit.node_id, hit.char_index.0);
    session.insert_text("Q").unwrap();
    assert_eq!(session.node_text("word"), Some("QItem"));
    session.undo().unwrap();

    let word = geo(&session, "word");
    let last = word
        .glyphs
        .iter()
        .rev()
        .find(|glyph| glyph.cluster != GlyphPosition::CLUSTER_NOT_SOURCE && glyph.x_advance.0 > 0)
        .unwrap();
    let y = word.y + last.y_offset + Pt(1);
    let right_pad = word.x + word.width - Pt(500);
    assert!(right_pad.0 > word.x.0 + last.x_offset.0 + last.x_advance.0);
    assert!(hit_glyph(word, right_pad, y).is_none());
    let hit = caret_in_boxes(&boxes_on(&session, 0, "word"), "Item", right_pad, y).unwrap();
    assert_eq!(hit.char_index, CharPos(4));
    place(&mut session, "word", hit.char_index.0);
    session.insert_text("Q").unwrap();
    assert_eq!(session.node_text("word"), Some("ItemQ"));
    session.undo().unwrap();

    let word = geo(&session, "word");
    let glyph = word
        .glyphs
        .iter()
        .find(|glyph| glyph.cluster == 0 && glyph.x_advance.0 > 0)
        .unwrap();
    let mid = word.x + glyph.x_offset + glyph.x_advance / 2;
    let y = word.y + glyph.y_offset + Pt(1);
    let hit = caret_in_boxes(&boxes_on(&session, 0, "word"), "Item", mid, y).unwrap();
    assert_eq!(hit.char_index, CharPos(1));
    place(&mut session, "word", 1);
    session.insert_text("Q").unwrap();
    assert_eq!(session.node_text("word"), Some("IQtem"));
    session.undo().unwrap();

    let blank = geo(&session, "blank");
    assert!(blank.glyphs.is_empty());
    let x = blank.x + blank.width / 2;
    let y = blank.y + blank.height / 2;
    assert!(hit_glyph(blank, x, y).is_none());
    let hit = caret_in_boxes(&boxes_on(&session, 0, "blank"), "", x, y).unwrap();
    assert_eq!(hit.node_id, "blank");
    assert_eq!(hit.char_index, CharPos(0));
    place(&mut session, "blank", 0);
    session.insert_text("Q").unwrap();
    assert_eq!(session.node_text("blank"), Some("Q"));
    session.undo().unwrap();

    let gaps = geo(&session, "gaps");
    assert!(
        gaps.glyphs.is_empty(),
        "whitespace-only text paints no glyph"
    );
    let x = gaps.x + gaps.width / 2;
    let y = gaps.y + gaps.height / 2;
    let hit = caret_in_boxes(&boxes_on(&session, 0, "gaps"), "   ", x, y).unwrap();
    assert_eq!(hit.node_id, "gaps");
    assert_eq!(hit.char_index, CharPos(0));
    place(&mut session, "gaps", 0);
    session.insert_text("Q").unwrap();
    assert_eq!(session.node_text("gaps"), Some("Q   "));
    assert_matches(&session);
}

#[test]
fn structure_commands_do_not_split_a_cell() {
    let mut session = open_inline();
    let before = node_count(&session);
    place(&mut session, "word", 2);
    let err = session.enter().unwrap_err();
    assert!(
        err.to_string().contains("Cannot split across a table cell"),
        "{err}"
    );
    assert_eq!(node_count(&session), before);

    place(&mut session, "word", 0);
    session.select_all();
    assert!(session.copy_selection().is_some());
    place(&mut session, "blank", 0);
    let err = session.paste().unwrap_err();
    assert!(
        err.to_string().contains("Cannot paste across a table cell"),
        "{err}"
    );
    assert_eq!(node_count(&session), before);
    assert_eq!(session.node_text("blank"), Some(""));

    place(&mut session, "word", 1);
    session.insert_text("Q").unwrap();
    assert_eq!(session.node_text("word"), Some("IQtem"));
    assert_eq!(node_count(&session), before);

    let err = session.insert_table().unwrap_err();
    assert!(err.to_string().contains("table cell"), "{err}");
    let err = session.insert_rule().unwrap_err();
    assert!(err.to_string().contains("table cell"), "{err}");
    let err = session.insert_page_break().unwrap_err();
    assert!(err.to_string().contains("table cell"), "{err}");
    assert_eq!(node_count(&session), before);
}

#[test]
fn insert_table_places_the_caret_in_the_first_cell() {
    let mut session = EditSession::open(package_with(
        manifest(
            "one",
            common::page(595_000, 842_000),
            doc(vec![para("p", "Hello")]),
        ),
        THEME,
        roboto(),
    ))
    .unwrap();
    place(&mut session, "p", 1);
    let caret = session.insert_table().unwrap();
    assert_eq!(caret.node_id, "root.table1.a");
    assert_eq!(caret.char_index, CharPos(0));
    assert_eq!(session.caret(), Some(&caret));
    assert_eq!(session.node_text("root.table1.a"), Some(""));
    session.insert_text("Q").unwrap();
    assert_eq!(session.node_text("root.table1.a"), Some("Q"));
    assert_matches(&session);
}

#[test]
fn repeated_header_click_uses_the_page_that_was_hit() {
    let session = EditSession::open(header_package()).expect("header table");
    let pages: Vec<usize> = session
        .geometry()
        .pages
        .iter()
        .enumerate()
        .filter(|(page, _)| !boxes_on(&session, *page, "head").is_empty())
        .map(|(page, _)| page)
        .collect();
    assert!(
        pages.len() >= 2,
        "head is repeated, pages {}",
        session.geometry().pages.len()
    );
    let page = pages[1];
    let node = boxes_on(&session, page, "head")[0];
    let glyph = node
        .glyphs
        .iter()
        .find(|glyph| glyph.cluster == 0 && glyph.x_advance.0 > 0)
        .expect("header glyph");
    let text = session.node_text("head").unwrap();
    let mid = node.x + glyph.x_offset + glyph.x_advance / 2;
    let y = node.y + glyph.y_offset + Pt(1);
    let hit = caret_in_boxes(&boxes_on(&session, page, "head"), text, mid, y).unwrap();
    assert_eq!(hit.node_id, "head");
    assert_eq!(hit.char_index, CharPos(1), "right half of page {page}");
    let left = node.x + glyph.x_offset + Pt(1);
    let hit = caret_in_boxes(&boxes_on(&session, page, "head"), text, left, y).unwrap();
    assert_eq!(hit.char_index, CharPos(0), "left half of page {page}");

    // Same local x is the left half of a wide glyph and the right half of a narrow one.
    // Passing the other page's box would choose the wrong half.
    let narrow = glyph_box(100);
    let wide = glyph_box(200);
    let x = Pt(60);
    let y = Pt(5);
    assert_eq!(
        caret_in_boxes(&[&wide], "Head", x, y).unwrap().char_index,
        CharPos(0)
    );
    assert_eq!(
        caret_in_boxes(&[&narrow], "Head", x, y).unwrap().char_index,
        CharPos(1)
    );

    let mut marker = glyph_box(80);
    marker.glyphs[0].cluster = GlyphPosition::CLUSTER_NOT_SOURCE;
    assert!(caret_in_boxes(&[&marker], "Head", Pt(20), Pt(5)).is_none());

    // The mark occupies only its own line. Space under it is padding and snaps.
    marker.height = Pt(40);
    marker.glyphs.push(GlyphPosition {
        glyph_id: 2,
        cluster: 0,
        x_offset: Pt(100),
        y_offset: Pt(20),
        x_advance: Pt(40),
        y_advance: Pt(0),
    });
    assert!(caret_in_boxes(&[&marker], "Head", Pt(20), Pt(5)).is_none());
    let under = caret_in_boxes(&[&marker], "Head", Pt(20), Pt(25)).unwrap();
    assert_eq!(under.node_id, "head");
    assert_eq!(under.char_index, CharPos(0));
}

fn glyph_box(advance: i128) -> GeometryNode {
    GeometryNode {
        id: "head".into(),
        x: Pt(0),
        y: Pt(0),
        width: Pt(400),
        height: Pt(20),
        glyphs: vec![GlyphPosition {
            glyph_id: 1,
            cluster: 0,
            x_offset: Pt(0),
            y_offset: Pt(0),
            x_advance: Pt(advance),
            y_advance: Pt(0),
        }],
        text_runs: vec![],
        fill_rects: vec![],
        children: vec![],
    }
}
