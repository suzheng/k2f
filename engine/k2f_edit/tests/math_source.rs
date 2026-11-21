//! Formula edits replace TeX. Strokes are not an insertion point.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{compile_like, doc, manifest, package_with, page, para, roboto, THEME};
use k2f_core::{find_node, BreakInside, CharPos, GeometryNode, GlyphPosition, NodeContent, Pt, SemanticNode};
use k2f_edit::{caret_from_point, dirty_range, Caret, DirtyRange, EditError, EditSession, EditTxn};

fn theme() -> String {
    THEME.replacen(
        "\"body\":",
        "\"math\": { \"font_family\": \"NotoSansMath-Regular\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \"body\":",
        1,
    )
}

fn noto_math() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/fonts/NotoSansMath-Regular.ttf");
    fs::read(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

fn formula(tex: &str) -> SemanticNode {
    SemanticNode {
        id: "eq".into(),
        role: "math".into(),
        break_inside: BreakInside::Avoid,
        content: NodeContent::Math(tex.into()),
        ..Default::default()
    }
}

fn open(tex: &str) -> EditSession {
    let mut package = package_with(
        manifest(
            "math",
            page(595_000, 842_000),
            doc(vec![
                para("before", "Before"),
                formula(tex),
                para("after", "After the formula."),
            ]),
        ),
        &theme(),
        roboto(),
    );
    package
        .fonts
        .insert("assets/fonts/NotoSansMath-Regular.ttf".into(), noto_math());
    EditSession::open(package).expect("formula")
}

fn assert_matches(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
}

fn formula_box(session: &EditSession) -> &GeometryNode {
    fn walk(node: &GeometryNode) -> Option<&GeometryNode> {
        if node.id == "eq" {
            return Some(node);
        }
        node.children.iter().find_map(walk)
    }
    session
        .geometry()
        .pages
        .iter()
        .find_map(|page| walk(&page.root))
        .expect("eq box")
}

fn place_before(session: &mut EditSession) {
    session.place_caret(
        Caret {
            node_id: "before".into(),
            char_index: CharPos(0),
        },
        false,
    );
}

fn assert_no_undo(session: &mut EditSession) {
    let err = session.undo().unwrap_err();
    assert!(matches!(err, EditError::EmptyHistory), "{err}");
}

#[test]
fn replace_tex_matches_compile_and_undo_restores() {
    let mut session = open("x");
    let DirtyRange::Nodes(ids) = dirty_range(
        &session.package().root,
        &EditTxn::Flow {
            node_id: "eq".into(),
        },
    ) else {
        panic!("formula source must relayout");
    };
    assert!(ids.iter().any(|id| id == "eq"));
    assert!(ids.iter().any(|id| id == "after"));
    assert!(!ids.iter().any(|id| id == "before"));

    place_before(&mut session);
    session.replace_math_source("eq", r"\frac{1}{2}").unwrap();
    assert_eq!(session.node_text("eq"), Some(r"\frac{1}{2}"));
    assert_eq!(
        session.caret().map(|caret| caret.node_id.as_str()),
        Some("before")
    );
    assert_matches(&session);

    session.undo().unwrap();
    assert_eq!(session.node_text("eq"), Some("x"));
    assert_matches(&session);
    assert_no_undo(&mut session);
}

#[test]
fn nfc_runs_before_layout_and_a_rejected_form_is_dropped() {
    let mut session = open("x");
    let err = session.replace_math_source("eq", "a\u{0301}").unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("U+00E1"),
        "layout should see the composed letter, got {msg}"
    );
    assert_eq!(session.node_text("eq"), Some("x"));
    assert_matches(&session);
    assert_no_undo(&mut session);

    session.replace_math_source("eq", "x").unwrap();
    assert_no_undo(&mut session);
}

#[test]
fn rejected_source_restores_the_tree_and_skips_undo() {
    let mut session = open("x");
    place_before(&mut session);
    let before = find_node(&session.package().root, "before")
        .unwrap()
        .content
        .clone();

    let err = session
        .write_node_text("eq", r"\notacommand")
        .unwrap_err();
    assert!(err.to_string().contains("MATH"), "{err}");
    assert_eq!(session.node_text("eq"), Some("x"));
    assert_eq!(
        session.caret().map(|caret| (caret.node_id.as_str(), caret.char_index)),
        Some(("before", CharPos(0)))
    );
    assert_matches(&session);
    assert_no_undo(&mut session);

    let err = session.replace_math_source("eq", "   ").unwrap_err();
    assert!(err.to_string().contains("empty TeX"), "{err}");
    assert_eq!(session.node_text("eq"), Some("x"));
    assert_matches(&session);
    assert_no_undo(&mut session);

    let err = session.replace_math_source("before", "z").unwrap_err();
    assert!(err.to_string().contains("not a formula"), "{err}");
    assert_eq!(
        &find_node(&session.package().root, "before").unwrap().content,
        &before
    );
    assert_no_undo(&mut session);
}

#[test]
fn formula_point_is_not_a_caret() {
    let session = open("x");
    let node = formula_box(&session);
    assert!(!node.glyphs.is_empty());
    assert!(node
        .glyphs
        .iter()
        .all(|glyph| glyph.cluster == GlyphPosition::CLUSTER_NOT_SOURCE));
    let x = Pt(node.x.0 + node.width.0 / 2);
    let y = Pt(node.y.0 + node.height.0 / 2);
    assert!(caret_from_point(node, "x", x, y).is_none());
}

#[test]
fn caret_on_the_formula_is_cleared_when_the_source_changes() {
    let mut session = open("x");
    session.place_caret(
        Caret {
            node_id: "eq".into(),
            char_index: CharPos(0),
        },
        false,
    );
    session.replace_math_source("eq", "y").unwrap();
    assert!(session.caret().is_none());
    assert!(session.caret_mark().is_none());
    assert_eq!(session.node_text("eq"), Some("y"));
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(session.node_text("eq"), Some("x"));
    assert_eq!(
        session.caret().map(|caret| caret.node_id.as_str()),
        Some("eq")
    );
    assert!(
        session.caret_mark().is_none(),
        "a restored formula caret is not a stroke insertion point"
    );
}

#[test]
fn typing_find_and_emphasis_do_not_enter_the_source() {
    let mut session = open("x");
    let children = child_count(&session);
    place_on_formula(&mut session);
    assert!(session.caret_mark().is_none());

    let err = session.insert_text("z").unwrap_err();
    assert!(err.to_string().contains("TeX"), "{err}");
    let err = session.backspace().unwrap_err();
    assert!(err.to_string().contains("TeX"), "{err}");
    let err = session.delete_forward().unwrap_err();
    assert!(err.to_string().contains("TeX"), "{err}");
    let err = session.enter().unwrap_err();
    assert!(err.to_string().contains("TeX"), "{err}");
    let err = session.set_preedit("z").unwrap_err();
    assert!(err.to_string().contains("TeX"), "{err}");
    assert_eq!(session.node_text("eq"), Some("x"));
    assert_eq!(child_count(&session), children);
    assert_no_undo(&mut session);

    session.place_caret(
        Caret {
            node_id: "eq".into(),
            char_index: CharPos(1),
        },
        true,
    );
    assert_eq!(session.selection(), Some((CharPos(0), CharPos(1))));
    let err = session.toggle_emphasis().unwrap_err();
    assert!(err.to_string().contains("TeX"), "{err}");
    let err = session.insert_text("z").unwrap_err();
    assert!(err.to_string().contains("TeX"), "{err}");
    assert_eq!(session.selection(), Some((CharPos(0), CharPos(1))));
    assert_eq!(session.node_text("eq"), Some("x"));
    assert_no_undo(&mut session);

    let err = session.find("x").unwrap_err();
    assert!(err.to_string().contains("no match"), "{err}");
    assert_eq!(session.caret().map(|caret| caret.node_id.as_str()), Some("eq"));

    let landed = session.find("formula").unwrap();
    assert_eq!(landed.node_id, "after");
}

#[test]
fn rejected_source_keeps_the_selection_and_a_later_edit_matches() {
    let mut session = open("x");
    place_on_formula(&mut session);
    session.place_caret(
        Caret {
            node_id: "eq".into(),
            char_index: CharPos(1),
        },
        true,
    );
    let err = session
        .replace_math_source("eq", r"\notacommand")
        .unwrap_err();
    assert!(err.to_string().contains("MATH"), "{err}");
    assert_eq!(session.node_text("eq"), Some("x"));
    assert_eq!(session.selection(), Some((CharPos(0), CharPos(1))));
    assert_no_undo(&mut session);

    session.replace_math_source("eq", "y").unwrap();
    assert_eq!(session.node_text("eq"), Some("y"));
    assert_matches(&session);
}

fn place_on_formula(session: &mut EditSession) {
    session.place_caret(
        Caret {
            node_id: "eq".into(),
            char_index: CharPos(0),
        },
        false,
    );
}

fn child_count(session: &EditSession) -> usize {
    match &session.package().root.content {
        NodeContent::Container { children } => children.len(),
        _ => 0,
    }
}
