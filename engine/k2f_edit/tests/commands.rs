//! Split, merge, format, paste, and insert. Geometry matches a full compile.

mod common;

use common::{
    compile_like, doc, form_package, fr_table_package, include_package, list_package, load_example,
    manifest, package_with, page, para, roboto, THEME,
};
use k2f_core::{
    is_valid_node_id, BreakBefore, CharPos, CodeBlockValue, GeometryNode, GlyphPosition, Modifier,
    NodeContent, SemanticNode,
};
use k2f_edit::{Caret, EditSession};

fn assert_matches(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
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

fn rich_theme() -> String {
    THEME.replacen(
        "\"body\":",
        "\"h1\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\", \"variants\": { \"note\": {} } }, \
         \"h2\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \
         \"h3\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \
         \"h4\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \
         \"rule\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \
         \"math\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \
         \"code_block\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \
         \"body\":",
        1,
    )
}

fn two_paras() -> k2f_package::Package {
    let mut body = para("root.p", "Hello");
    body.modifiers.push(Modifier {
        range: [0, 4],
        mod_type: "emphasis".into(),
        intent: "strong".into(),
    });
    package_with(
        manifest("two", page(595_000, 842_000), doc(vec![body])),
        &rich_theme(),
        roboto(),
    )
}

fn ids(session: &EditSession) -> Vec<String> {
    let mut out = Vec::new();
    k2f_core::for_each_node(&session.package().root, &mut |node| {
        out.push(node.id.clone())
    });
    out
}

fn node<'a>(session: &'a EditSession, id: &str) -> &'a SemanticNode {
    k2f_core::find_in_trees(
        &session.package().root,
        &session.package().manifest.running_blocks,
        id,
    )
    .unwrap_or_else(|| panic!("missing {id}"))
}

fn find_geo<'a>(node: &'a GeometryNode, id: &str) -> Option<&'a GeometryNode> {
    if node.id == id {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_geo(child, id))
}

fn page_of(session: &EditSession, id: &str) -> Option<usize> {
    session
        .geometry()
        .pages
        .iter()
        .position(|page| find_geo(&page.root, id).is_some())
}

fn marker_glyphs(session: &EditSession, id: &str) -> Vec<u32> {
    session
        .geometry()
        .pages
        .iter()
        .find_map(|page| find_geo(&page.root, id))
        .unwrap_or_else(|| panic!("no geometry for {id}"))
        .glyphs
        .iter()
        .filter(|glyph| glyph.cluster == GlyphPosition::CLUSTER_NOT_SOURCE)
        .map(|glyph| glyph.glyph_id)
        .collect()
}

fn emphasized(id: &str, text: &str) -> SemanticNode {
    let mut node = para(id, text);
    node.modifiers.push(Modifier {
        range: [0, 2],
        mod_type: "emphasis".into(),
        intent: "strong".into(),
    });
    node
}

fn section(id: &str, children: Vec<SemanticNode>) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "section".into(),
        content: NodeContent::Container { children },
        ..Default::default()
    }
}

#[test]
fn enter_splits_modifiers_and_undo_restores_one_paragraph() {
    let mut session = EditSession::open(two_paras()).unwrap();
    place(&mut session, "root.p", 2);
    let caret = session.enter().unwrap();
    assert_ne!(caret.node_id, "root.p");
    assert!(is_valid_node_id(&caret.node_id));
    assert!(!caret.node_id.contains('-'));
    assert_eq!(
        ids(&session)
            .iter()
            .filter(|id| *id == &caret.node_id)
            .count(),
        1
    );
    assert_eq!(session.node_text("root.p"), Some("He"));
    assert_eq!(session.node_text(&caret.node_id), Some("llo"));
    assert_eq!(node(&session, "root.p").modifiers[0].range, [0, 2]);
    assert_eq!(node(&session, &caret.node_id).modifiers[0].range, [0, 2]);
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(session.node_text("root.p"), Some("Hello"));
    assert_eq!(node(&session, "root.p").modifiers[0].range, [0, 4]);
    assert_eq!(ids(&session).len(), 2);
    assert_matches(&session);
}

#[test]
fn merge_restores_text_and_refuses_another_include_file() {
    let mut same = include_package();
    same.root = doc(vec![section(
        "ch",
        vec![emphasized("ch.a", "Hello"), emphasized("ch.b", "World")],
    )]);
    same.include_map.clear();
    same.include_map
        .insert("ch".into(), "content/ch.json".into());
    let map = same.include_map.clone();
    let mut session = EditSession::open(same).unwrap();
    place(&mut session, "ch.b", 0);
    session.backspace().unwrap();
    assert_eq!(session.node_text("ch.a"), Some("HelloWorld"));
    assert!(session.node_text("ch.b").is_none());
    let mods = &node(&session, "ch.a").modifiers;
    assert_eq!(mods[0].range, [0, 2]);
    assert_eq!(mods[1].range, [5, 7]);
    assert_eq!(session.package().include_map, map);
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(session.node_text("ch.a"), Some("Hello"));
    assert_eq!(session.node_text("ch.b"), Some("World"));

    let mut split = include_package();
    split.root = doc(vec![para("left", "Hello"), para("right", "World")]);
    split.include_map.clear();
    split
        .include_map
        .insert("right".into(), "content/right.json".into());
    let map = split.include_map.clone();
    let mut session = EditSession::open(split).unwrap();
    place(&mut session, "right", 0);
    let err = session.backspace().unwrap_err().to_string();
    assert!(err.contains("include"), "{err}");
    assert_eq!(session.node_text("left"), Some("Hello"));
    assert_eq!(session.node_text("right"), Some("World"));
    assert_eq!(session.package().include_map, map);
}

#[test]
fn backspace_does_not_swallow_a_table_form_math_or_code() {
    let mut table = EditSession::open(fr_table_package()).unwrap();
    let before = serde_json::to_string(&table.package().root).unwrap();
    place(&mut table, "b", 0);
    table.backspace().unwrap();
    assert_eq!(
        serde_json::to_string(&table.package().root).unwrap(),
        before
    );

    let mut form = form_package();
    if let NodeContent::Container { children } = &mut form.root.content {
        children.push(para("tail", "After"));
    }
    let mut session = EditSession::open(form).unwrap();
    let before = serde_json::to_string(&session.package().root).unwrap();
    place(&mut session, "tail", 0);
    session.backspace().unwrap();
    assert_eq!(
        serde_json::to_string(&session.package().root).unwrap(),
        before
    );

    let barrier = package_with(
        manifest(
            "barrier",
            page(595_000, 842_000),
            doc(vec![
                para("lead", "Before"),
                SemanticNode {
                    id: "formula".into(),
                    role: "math".into(),
                    content: NodeContent::Math("x".into()),
                    ..Default::default()
                },
                para("after_math", "After"),
                SemanticNode {
                    id: "code".into(),
                    role: "code_block".into(),
                    content: NodeContent::CodeBlock(CodeBlockValue::Text("let n = 1;".into())),
                    ..Default::default()
                },
                para("after_code", "Tail"),
            ]),
        ),
        &rich_theme(),
        roboto(),
    );
    let mut session = EditSession::open(barrier).unwrap();
    let before = serde_json::to_string(&session.package().root).unwrap();
    place(&mut session, "after_math", 0);
    session.backspace().unwrap();
    place(&mut session, "after_code", 0);
    session.backspace().unwrap();
    assert_eq!(
        serde_json::to_string(&session.package().root).unwrap(),
        before
    );
}

#[test]
fn format_keeps_allowed_types_and_external_paste_drops_font_size() {
    let mut session = EditSession::open(two_paras()).unwrap();
    place(&mut session, "root.p", 0);
    session.place_caret(
        Caret {
            node_id: "root.p".into(),
            char_index: CharPos(5),
        },
        true,
    );
    session.toggle_emphasis().unwrap();
    assert!(node(&session, "root.p")
        .modifiers
        .iter()
        .all(|m| m.mod_type == "emphasis"));
    let err = session
        .toggle_modifier("font-size", "12")
        .unwrap_err()
        .to_string();
    assert!(err.contains("not allowed"), "{err}");
    session.set_role("root.p", "h1", Some("note")).unwrap();
    assert_eq!(node(&session, "root.p").role, "h1");
    assert_eq!(node(&session, "root.p").variant.as_deref(), Some("note"));
    assert!(session.set_role("root.p", "no-such", None).is_err());
    assert_eq!(node(&session, "root.p").role, "h1");
    session.set_link("https://example.com/spec").unwrap();
    assert!(node(&session, "root.p")
        .modifiers
        .iter()
        .any(|m| m.mod_type == "link" && m.intent == "https://example.com/spec"));

    place(&mut session, "root.p", 5);
    session
        .paste_external(
            r##"{"text":"Hi","font-size":"12pt","color":"#ff0000","modifiers":[{"range":[0,2],"type":"font-size","intent":"x"},{"range":[0,2],"type":"emphasis","intent":"strong"}]}"##,
        )
        .unwrap();
    let pasted = node(&session, "root.p");
    let json = serde_json::to_value(pasted).unwrap();
    assert!(json.get("font-size").is_none());
    assert!(json.get("color").is_none());
    assert!(json.get("font-family").is_none());
    assert!(pasted
        .modifiers
        .iter()
        .all(|m| m.mod_type != "font-size" && m.mod_type != "color"));
    assert!(pasted.modifiers.iter().any(|m| m.mod_type == "emphasis"));
    k2f_core::validate_semantic_tree(&session.package().root).unwrap();
    assert_matches(&session);

    session.select_all();
    session.copy_selection();
    let end = session.node_text("root.p").unwrap().chars().count();
    place(&mut session, "root.p", end);
    session.paste().unwrap();
    let pasted_id = ids(&session)
        .into_iter()
        .find(|id| id != "root" && id != "root.p")
        .unwrap();
    let pasted = node(&session, &pasted_id);
    assert_eq!(pasted.role, "h1");
    assert_eq!(pasted.variant.as_deref(), Some("note"));
    assert!(pasted.modifiers.iter().any(|m| m.mod_type == "emphasis"));
    assert!(pasted.modifiers.iter().all(|m| {
        matches!(
            m.mod_type.as_str(),
            "emphasis" | "link" | "underline" | "strikethrough" | "subscript" | "superscript"
        )
    }));
    assert_matches(&session);
}

#[test]
fn inserts_match_compile_and_a_list_changes_later_markers() {
    let mut session = EditSession::open(two_paras()).unwrap();
    place(&mut session, "root.p", 1);
    let heading = session.insert_heading(1).unwrap();
    assert_eq!(node(&session, &heading.node_id).role, "h1");
    assert!(node(&session, &heading.node_id).keep_with_next);
    session.insert_rule().unwrap();
    session.insert_table().unwrap();
    place(&mut session, &heading.node_id, 0);
    let broken = session.insert_page_break().unwrap();
    assert_eq!(
        node(&session, &broken.node_id).break_before,
        BreakBefore::Page
    );
    session.insert_text("Next").unwrap();
    assert_matches(&session);
    let first = page_of(&session, "root.p").unwrap();
    let next = page_of(&session, &broken.node_id).unwrap();
    assert!(next > first, "page break stayed on page {next}");

    let mut session = EditSession::open(list_package()).unwrap();
    let before = marker_glyphs(&session, "li1");
    place(&mut session, "li0", 1);
    let split = session.enter().unwrap();
    assert_eq!(
        node(&session, &split.node_id).list_id.as_deref(),
        Some("list_a")
    );
    assert_ne!(marker_glyphs(&session, "li1"), before);
    assert_matches(&session);
    let before = marker_glyphs(&session, "li1");
    session.insert_list_near_caret().unwrap();
    assert_ne!(marker_glyphs(&session, "li1"), before);
    assert_matches(&session);
}

#[test]
fn contract_save_keeps_include_fragments() {
    let mut session = EditSession::open(load_example("contract")).unwrap();
    place(&mut session, "contract.clause_1", 1);
    session.enter().unwrap();
    assert!(session.package().include_map.len() >= 3);
    let bytes = session.publish().unwrap();
    let packed = k2f_package::unpack_bytes(&bytes).unwrap();
    assert!(packed.include_map.len() >= 3);
    let files = packed.to_file_map().unwrap();
    assert!(files.contains_key("content/clauses_1_3.json"));
    assert!(files.contains_key("content/root.json"));
    let root = String::from_utf8(files["content/root.json"].clone()).unwrap();
    let chapter = String::from_utf8(files["content/clauses_1_3.json"].clone()).unwrap();
    assert!(root.contains("include"));
    assert!(chapter.contains("contract.clause_1"));
    assert!(!root.contains("承包方应按附件"));
}

#[test]
fn split_inside_an_include_file_stays_in_that_file() {
    let mut package = include_package();
    package.root = doc(vec![section("ch", vec![para("ch.a", "Hello")])]);
    package.include_map.clear();
    package
        .include_map
        .insert("ch".into(), "content/ch.json".into());
    let mut session = EditSession::open(package).unwrap();
    place(&mut session, "ch.a", 2);
    let caret = session.enter().unwrap();
    let files = session.package().to_file_map().unwrap();
    let chapter = String::from_utf8(files["content/ch.json"].clone()).unwrap();
    let root = String::from_utf8(files["content/root.json"].clone()).unwrap();
    assert!(chapter.contains("ch.a"), "{chapter}");
    assert!(chapter.contains(&caret.node_id), "{chapter}");
    assert!(!root.contains(&caret.node_id), "{root}");
}

#[test]
fn backspace_deletes_each_selected_sibling_then_undoes_one_step() {
    let mut session = EditSession::open(package_with(
        manifest(
            "pair",
            page(595_000, 842_000),
            doc(vec![
                emphasized("root.a", "Hello"),
                emphasized("root.b", "World"),
            ]),
        ),
        &rich_theme(),
        roboto(),
    ))
    .unwrap();
    place(&mut session, "root.a", 4);
    session.place_caret(
        Caret {
            node_id: "root.b".into(),
            char_index: CharPos(3),
        },
        true,
    );
    session.backspace().unwrap();
    assert_eq!(session.node_text("root.a"), Some("Hell"));
    assert_eq!(session.node_text("root.b"), Some("ld"));
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(session.node_text("root.a"), Some("Hello"));
    assert_eq!(session.node_text("root.b"), Some("ld"));
    session.undo().unwrap();
    assert_eq!(session.node_text("root.b"), Some("World"));

    place(&mut session, "root.a", 0);
    session.place_caret(
        Caret {
            node_id: "root.b".into(),
            char_index: CharPos(5),
        },
        true,
    );
    session.toggle_emphasis().unwrap();
    for id in ["root.a", "root.b"] {
        assert!(
            node(&session, id)
                .modifiers
                .iter()
                .any(|m| m.mod_type == "emphasis" && m.range == [0, 5]),
            "{id}"
        );
    }
    assert_matches(&session);
}

#[test]
fn find_lands_inside_the_matching_node() {
    let mut session = EditSession::open(two_paras()).unwrap();
    let caret = session.find("llo").unwrap();
    assert_eq!(caret.node_id, "root.p");
    assert_eq!(caret.char_index, CharPos(2));
}

#[test]
fn blank_from_keeps_embedded_fonts_and_an_empty_body() {
    let template = two_paras();
    let blank = EditSession::blank_from(&template);
    assert!(blank.include_map.is_empty());
    assert!(blank.lock_json.is_none());
    let session = EditSession::open(blank).unwrap();
    assert!(!session.fonts().is_empty());
    assert_eq!(session.node_text("body"), Some(""));
    assert_eq!(session.package().root.role, "document");
}
