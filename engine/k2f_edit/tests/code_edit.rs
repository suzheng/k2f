//! Code blocks: type into the source, keep `Text` versus `Lines`, newline stays in the node.

mod common;

use common::{compile_like, doc, manifest, package_with, page, para, roboto, THEME};
use k2f_core::{
    find_node, CharPos, CodeBlockValue, GeometryNode, GlyphPosition, NodeContent, Pt, SemanticNode,
};
use k2f_edit::{caret_in_boxes, Caret, EditError, EditSession};

fn theme() -> String {
    THEME.replacen(
        "\"body\":",
        "\"code_block\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \"body\":",
        1,
    )
}

fn code(value: CodeBlockValue) -> SemanticNode {
    SemanticNode {
        id: "src".into(),
        role: "code_block".into(),
        preserve_whitespace: Some(true),
        content: NodeContent::CodeBlock(value),
        ..Default::default()
    }
}

fn open(value: CodeBlockValue) -> EditSession {
    let package = package_with(
        manifest(
            "code",
            page(595_000, 842_000),
            doc(vec![
                para("before", "Before"),
                code(value),
                para("after", "After"),
            ]),
        ),
        &theme(),
        roboto(),
    );
    EditSession::open(package).expect("code block")
}

fn assert_matches(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
}

fn place(session: &mut EditSession, index: usize) {
    session.place_caret(
        Caret {
            node_id: "src".into(),
            char_index: CharPos(index),
        },
        false,
    );
}

fn node<'a>(session: &'a EditSession) -> &'a SemanticNode {
    find_node(&session.package().root, "src").expect("src")
}

fn payload(session: &EditSession) -> &CodeBlockValue {
    match &node(session).content {
        NodeContent::CodeBlock(value) => value,
        _ => panic!("src is not a code block"),
    }
}

fn code_box(session: &EditSession) -> &GeometryNode {
    fn walk(node: &GeometryNode) -> Option<&GeometryNode> {
        if node.id == "src" {
            return Some(node);
        }
        node.children.iter().find_map(walk)
    }
    session
        .geometry()
        .pages
        .iter()
        .find_map(|page| walk(&page.root))
        .expect("src box")
}

fn child_ids(session: &EditSession) -> Vec<String> {
    match &session.package().root.content {
        NodeContent::Container { children } => {
            children.iter().map(|child| child.id.clone()).collect()
        }
        _ => panic!("root"),
    }
}

fn assert_code_shape(session: &EditSession) {
    let node = node(session);
    assert_eq!(node.id, "src");
    assert_eq!(node.role, "code_block");
    assert_eq!(node.preserve_whitespace, Some(true));
    assert!(node.modifiers.is_empty());
}

#[test]
fn insert_identifier_in_the_middle_matches_compile() {
    let mut session = open(CodeBlockValue::Text("alpha beta".into()));
    let kids = child_ids(&session);
    place(&mut session, 6);
    session.insert_text("foo").unwrap();
    assert_eq!(
        payload(&session),
        &CodeBlockValue::Text("alpha foobeta".into())
    );
    assert!(serde_json::to_value(payload(&session)).unwrap().is_string());
    assert_code_shape(&session);
    assert_eq!(child_ids(&session), kids);
    assert_matches(&session);

    session.undo().unwrap();
    assert_eq!(
        payload(&session),
        &CodeBlockValue::Text("alpha beta".into())
    );
    assert_matches(&session);
}

#[test]
fn enter_inserts_a_newline_and_keeps_the_node() {
    let mut session = open(CodeBlockValue::Text("alpha beta".into()));
    let kids = child_ids(&session);
    place(&mut session, 0);
    session.backspace().unwrap();
    assert_eq!(
        payload(&session),
        &CodeBlockValue::Text("alpha beta".into())
    );
    assert_eq!(session.node_text("before"), Some("Before"));
    session.place_caret(
        Caret {
            node_id: "after".into(),
            char_index: CharPos(0),
        },
        false,
    );
    session.backspace().unwrap();
    assert_eq!(session.node_text("after"), Some("After"));
    assert_eq!(session.node_text("before"), Some("Before"));
    assert_eq!(child_ids(&session), kids);
    place(&mut session, 10);
    session.move_grapheme(false, false);
    assert_eq!(session.caret().map(|caret| caret.node_id.as_str()), Some("src"));
    assert_eq!(session.caret().map(|caret| caret.char_index), Some(CharPos(10)));
    place(&mut session, 0);
    session.move_grapheme(true, false);
    assert_eq!(session.caret().map(|caret| caret.char_index), Some(CharPos(0)));
    assert_eq!(session.caret().map(|caret| caret.node_id.as_str()), Some("src"));

    place(&mut session, 6);
    session.enter().unwrap();
    assert_eq!(
        payload(&session),
        &CodeBlockValue::Text("alpha \nbeta".into())
    );
    assert!(serde_json::to_value(payload(&session)).unwrap().is_string());
    assert_code_shape(&session);
    assert_eq!(child_ids(&session), kids);
    assert_eq!(
        session.caret().map(|caret| caret.node_id.as_str()),
        Some("src")
    );
    assert_matches(&session);
}

#[test]
fn lines_round_trip_stays_an_array_and_matches_compile() {
    let original = vec!["alpha".to_string(), "beta".to_string(), "gamma".to_string()];
    let mut session = open(CodeBlockValue::Lines(original.clone()));
    let kids = child_ids(&session);

    place(&mut session, 8);
    session.set_preedit("Q").unwrap();
    assert_eq!(payload(&session), &CodeBlockValue::Lines(original.clone()));
    assert_eq!(
        session.shown_text("src").as_deref(),
        Some("alpha\nbeQta\ngamma")
    );

    session.commit_preedit().unwrap();
    assert_eq!(
        payload(&session),
        &CodeBlockValue::Lines(vec!["alpha".into(), "beQta".into(), "gamma".into()])
    );
    assert!(serde_json::to_value(&node(&session).content).unwrap()["value"].is_array());
    assert_code_shape(&session);
    assert_matches(&session);

    session.backspace().unwrap();
    assert_eq!(payload(&session), &CodeBlockValue::Lines(original.clone()));
    assert_eq!(child_ids(&session), kids);
    assert_matches(&session);

    place(&mut session, 6);
    session.enter().unwrap();
    assert_eq!(
        payload(&session),
        &CodeBlockValue::Lines(vec![
            "alpha".into(),
            String::new(),
            "beta".into(),
            "gamma".into()
        ])
    );
    assert_eq!(child_ids(&session), kids);
    assert_code_shape(&session);
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(payload(&session), &CodeBlockValue::Lines(original));

    let found = session.find("gamma").unwrap();
    assert_eq!(found.node_id, "src");
    assert_eq!(found.char_index, CharPos(11));
}

#[test]
fn newline_preedit_commits_inside_lines_and_matches_compile() {
    let original = vec!["alpha".to_string(), "beta".to_string(), "gamma".to_string()];
    let mut session = open(CodeBlockValue::Lines(original.clone()));
    let kids = child_ids(&session);
    place(&mut session, 6);
    session.set_preedit("\n").unwrap();
    assert_eq!(payload(&session), &CodeBlockValue::Lines(original.clone()));
    assert_eq!(
        session.shown_text("src").as_deref(),
        Some("alpha\n\nbeta\ngamma")
    );
    session.commit_preedit().unwrap();
    assert_eq!(
        payload(&session),
        &CodeBlockValue::Lines(vec![
            "alpha".into(),
            String::new(),
            "beta".into(),
            "gamma".into()
        ])
    );
    assert!(serde_json::to_value(&node(&session).content).unwrap()["value"].is_array());
    assert_code_shape(&session);
    assert_eq!(child_ids(&session), kids);
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(payload(&session), &CodeBlockValue::Lines(original));
    assert_matches(&session);
}

#[test]
fn trailing_newline_keeps_the_caret_on_the_new_line() {
    let mut session = open(CodeBlockValue::Text("alpha".into()));
    let kids = child_ids(&session);
    place(&mut session, 5);
    session.enter().unwrap();
    assert_eq!(payload(&session), &CodeBlockValue::Text("alpha\n".into()));
    assert!(serde_json::to_value(payload(&session)).unwrap().is_string());
    assert_code_shape(&session);
    assert_eq!(child_ids(&session), kids);
    let caret = session.caret().expect("caret");
    assert_eq!(caret.node_id, "src");
    assert_eq!(caret.char_index, CharPos(6));
    session.move_line_edge(false, false);
    assert_eq!(session.caret().map(|caret| caret.char_index), Some(CharPos(6)));
    session.move_line_edge(true, false);
    assert_eq!(session.caret().map(|caret| caret.char_index), Some(CharPos(6)));
    let mark = session.caret_mark().expect("mark");
    let geo = code_box(&session);
    let first = geo
        .glyphs
        .iter()
        .map(|glyph| geo.y.0 + glyph.y_offset.0)
        .min()
        .expect("glyph");
    assert!(
        mark.y.0 > first,
        "blank line y {} is not below the first glyph {first}",
        mark.y.0
    );
    let hit = caret_in_boxes(
        &[geo],
        "alpha\n",
        Pt(mark.x.0 + 1),
        Pt(mark.y.0 + 1),
    )
    .expect("blank line");
    assert_eq!(hit.char_index, CharPos(6));
    assert_matches(&session);
}

#[test]
fn click_on_a_short_second_line_stays_there() {
    let session = open(CodeBlockValue::Lines(vec![
        "AAAAAAAAAA".into(),
        "b".into(),
    ]));
    let geo = code_box(&session);
    let bee = geo
        .glyphs
        .iter()
        .find(|glyph| glyph.cluster == 11)
        .expect("b");
    let y = geo.y + bee.y_offset + Pt(1);
    let x = geo.x + geo.width - Pt(1);
    let hit = caret_in_boxes(&[geo], "AAAAAAAAAA\nb", x, y).expect("line");
    assert!(
        hit.char_index.0 >= 11,
        "click on the short line landed at {}",
        hit.char_index
    );
    assert_matches(&session);
}

#[test]
fn newline_click_uses_the_source_line() {
    let glyph = |cluster, x, y, advance| GlyphPosition {
        glyph_id: 1,
        cluster,
        x_offset: Pt(x),
        y_offset: Pt(y),
        x_advance: Pt(advance),
        y_advance: Pt(0),
    };
    let node = GeometryNode {
        id: "src".into(),
        x: Pt(0),
        y: Pt(0),
        width: Pt(100),
        height: Pt(40),
        glyphs: vec![glyph(0, 0, 0, 100), glyph(2, 0, 20, 10)],
        text_runs: vec![],
        fill_rects: vec![],
        children: vec![],
    };
    let on_bee = caret_in_boxes(&[&node], "A\nb", Pt(2), Pt(25)).unwrap();
    assert_eq!(on_bee.char_index, CharPos(2));
    let past_bee = caret_in_boxes(&[&node], "A\nb", Pt(90), Pt(25)).unwrap();
    assert_eq!(past_bee.char_index, CharPos(3));

    let gapped = GeometryNode {
        glyphs: vec![glyph(0, 0, 0, 10), glyph(3, 0, 40, 10)],
        height: Pt(60),
        ..node
    };
    let blank = caret_in_boxes(&[&gapped], "A\n\nB", Pt(5), Pt(25)).unwrap();
    assert_eq!(blank.char_index, CharPos(2));
}

#[test]
fn emphasis_on_a_code_block_is_rejected() {
    for value in [
        CodeBlockValue::Text("alpha beta".into()),
        CodeBlockValue::Lines(vec!["alpha".into(), "beta".into(), "gamma".into()]),
    ] {
        let mut session = open(value);
        let before = serde_json::to_vec(node(&session)).unwrap();
        place(&mut session, 0);
        session.place_caret(
            Caret {
                node_id: "src".into(),
                char_index: CharPos(5),
            },
            true,
        );
        let err = session.toggle_emphasis().unwrap_err();
        assert!(matches!(err, EditError::Rejected(_)), "emphasis: {err}");
        assert!(err.to_string().contains("code block"), "status: {err}");
        assert_eq!(serde_json::to_vec(node(&session)).unwrap(), before);

        let err = session.set_link("https://example.com").unwrap_err();
        assert!(matches!(err, EditError::Rejected(_)), "link: {err}");
        assert_eq!(serde_json::to_vec(node(&session)).unwrap(), before);
        assert!(session.undo().is_err(), "a rejected format records no undo");
    }
}
