//! Move a sibling earlier or later, and set a stack gap or alignment.
//!
//! A drag is one of those. `EditSession` has no `set_x` or `set_y`.

mod common;

use std::collections::BTreeMap;

use common::{compile_like, doc, list_item, manifest, page, para, roboto, THEME};
use k2f_core::{
    find_node, Align, CodeBlockValue, FixedSizeHint, FormFieldKind, FormFieldSpec, GeometryNode,
    GlyphPosition, GridTrack, JustifyContent, LayoutHint, NodeContent, Pt, SemanticNode,
    StackDirection, TableDataSource, TableSpec,
};
use k2f_edit::{EditError, EditSession, SiblingStep};
use k2f_package::Package;

const FONT: &str = "assets/fonts/Roboto-Regular.ttf";

fn assert_matches(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
}

fn assert_no_undo(session: &mut EditSession) {
    let err = session.undo().unwrap_err();
    assert!(matches!(err, EditError::EmptyHistory), "{err}");
}

fn open(root: SemanticNode) -> EditSession {
    open_theme(THEME, root)
}

fn package(theme: &str, root: SemanticNode) -> Package {
    let mut fonts = BTreeMap::new();
    fonts.insert(FONT.into(), roboto());
    Package::from_engine_parts(
        "reorder".into(),
        None,
        None,
        manifest("reorder", page(595_000, 842_000), root),
        theme.to_string(),
        fonts,
        BTreeMap::new(),
    )
    .expect("package")
}

fn open_theme(theme: &str, root: SemanticNode) -> EditSession {
    EditSession::open(package(theme, root)).expect("open")
}

fn tree_bytes(session: &EditSession) -> Vec<u8> {
    serde_json::to_vec(&session.package().root).unwrap()
}

fn child_ids(session: &EditSession, parent: &str) -> Vec<String> {
    match &find_node(&session.package().root, parent).unwrap().content {
        NodeContent::Container { children } => {
            children.iter().map(|child| child.id.clone()).collect()
        }
        other => panic!("{parent} is {other:?}"),
    }
}

fn geo<'a>(session: &'a EditSession, id: &str) -> &'a GeometryNode {
    fn walk<'a>(node: &'a GeometryNode, id: &str) -> Option<&'a GeometryNode> {
        if node.id == id {
            return Some(node);
        }
        node.children.iter().find_map(|child| walk(child, id))
    }
    session
        .geometry()
        .pages
        .iter()
        .find_map(|page| walk(&page.root, id))
        .unwrap_or_else(|| panic!("missing {id}"))
}

fn marker_glyphs(session: &EditSession, id: &str) -> Vec<u32> {
    geo(session, id)
        .glyphs
        .iter()
        .filter(|glyph| glyph.cluster == GlyphPosition::CLUSTER_NOT_SOURCE)
        .map(|glyph| glyph.glyph_id)
        .collect()
}

fn has_coord_key(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(map) => {
            map.keys().any(|key| key == "x" || key == "y") || map.values().any(has_coord_key)
        }
        serde_json::Value::Array(items) => items.iter().any(has_coord_key),
        _ => false,
    }
}

fn stack(children: Vec<SemanticNode>) -> SemanticNode {
    SemanticNode {
        id: "pile".into(),
        role: "section".into(),
        layout: Some(LayoutHint::Stack {
            direction: StackDirection::Vertical,
            gap: 0,
            align_items: Align::Stretch,
            justify_content: JustifyContent::Start,
            size: FixedSizeHint::default(),
        }),
        content: NodeContent::Container { children },
        ..Default::default()
    }
}

fn columns() -> SemanticNode {
    SemanticNode {
        id: "cols".into(),
        role: "section".into(),
        layout: Some(LayoutHint::Columns {
            count: 2,
            gap: 8_000,
        }),
        content: NodeContent::Container {
            children: vec![para("c0", "Left"), para("c1", "Right")],
        },
        ..Default::default()
    }
}

fn cells() -> SemanticNode {
    SemanticNode {
        id: "sheet".into(),
        role: "table".into(),
        content: NodeContent::Table(TableSpec {
            column_widths: vec![GridTrack::Pt { pt: 120_000 }, GridTrack::Pt { pt: 120_000 }],
            header_rows: 0,
            gap: 0,
            row_gap: None,
            column_gap: None,
            data: TableDataSource::Inline {
                rows: vec![vec![para("cell0", "One"), para("cell1", "Two")]],
            },
        }),
        ..Default::default()
    }
}

fn section(id: &str, children: Vec<SemanticNode>) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "section".into(),
        content: NodeContent::Container { children },
        ..Default::default()
    }
}

fn code_theme() -> String {
    THEME.replacen(
        "\"body\":",
        "\"code_block\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \"body\":",
        1,
    )
}

#[test]
fn paragraphs_swap_match_compile_and_swap_back() {
    let mut session = open(doc(vec![
        para("p0", "Alpha"),
        para("p1", "Beta stays second."),
        cells(),
    ]));
    let original = tree_bytes(&session);
    let err = session
        .move_sibling("p0", SiblingStep::Earlier)
        .unwrap_err();
    assert!(
        err.to_string().contains("coordinate"),
        "the end of the flow must say a box cannot be dragged, got {err}"
    );
    assert_eq!(tree_bytes(&session), original);
    assert_no_undo(&mut session);
    let err = session
        .move_sibling("cell0", SiblingStep::Later)
        .unwrap_err();
    assert!(err.to_string().contains("cell"), "{err}");
    assert_eq!(tree_bytes(&session), original);
    assert_no_undo(&mut session);

    session.move_sibling("p0", SiblingStep::Later).unwrap();
    assert_eq!(child_ids(&session, "root"), ["p1", "p0", "sheet"]);
    assert_eq!(session.node_text("p0"), Some("Alpha"));
    assert_eq!(session.node_text("p1"), Some("Beta stays second."));
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(tree_bytes(&session), original);
    assert_matches(&session);
    session.redo().unwrap();
    assert_eq!(child_ids(&session, "root"), ["p1", "p0", "sheet"]);
    assert_matches(&session);
    let packed = session.publish().unwrap();
    let opened = EditSession::open(k2f_package::unpack_bytes(&packed).unwrap()).unwrap();
    assert_eq!(child_ids(&opened, "root"), ["p1", "p0", "sheet"]);
    assert_matches(&opened);

    session.move_sibling("p0", SiblingStep::Earlier).unwrap();
    assert_eq!(tree_bytes(&session), original);
}

#[test]
fn numbered_items_swap_rebuilds_the_next_marker() {
    let mut session = open(doc(vec![
        list_item("li0", "Alpha"),
        list_item("li1", "Beta"),
        list_item("li2", "Gamma"),
    ]));
    let height = geo(&session, "li1").height.0;
    let marker = marker_glyphs(&session, "li1");
    assert!(!marker.is_empty(), "the numbered marker should be drawn");
    session.move_sibling("li0", SiblingStep::Later).unwrap();
    assert_eq!(child_ids(&session, "root"), ["li1", "li0", "li2"]);
    assert_eq!(
        find_node(&session.package().root, "li0")
            .unwrap()
            .list_id
            .as_deref(),
        Some("list_a")
    );
    assert_eq!(
        find_node(&session.package().root, "li1")
            .unwrap()
            .list_id
            .as_deref(),
        Some("list_a")
    );
    assert_ne!(marker_glyphs(&session, "li1"), marker);
    assert_eq!(geo(&session, "li1").height.0, height);
    assert!(
        session.pagination_recomputed() >= 3,
        "a same-height marker change must not stop after the moved item"
    );
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(child_ids(&session, "root"), ["li0", "li1", "li2"]);
    assert_eq!(marker_glyphs(&session, "li1"), marker);
    assert_matches(&session);
}

#[test]
fn cross_include_move_keeps_both_files() {
    let mut split = package(
        THEME,
        doc(vec![
            para("left", "In the root file."),
            para("right", "In the include file."),
        ]),
    );
    split
        .include_map
        .insert("right".into(), "content/right.json".into());
    let map = split.include_map.clone();
    let mut session = EditSession::open(split).unwrap();
    let original = tree_bytes(&session);
    let files = session.package().to_file_map().unwrap();
    let root_file = files["content/root.json"].clone();
    let right_file = files["content/right.json"].clone();
    let err = session
        .move_sibling("left", SiblingStep::Later)
        .unwrap_err();
    assert!(err.to_string().contains("include"), "{err}");
    assert_eq!(tree_bytes(&session), original);
    assert_eq!(session.package().include_map, map);
    let files = session.package().to_file_map().unwrap();
    assert_eq!(files["content/root.json"], root_file);
    assert_eq!(files["content/right.json"], right_file);
    assert_no_undo(&mut session);

    let mut same = package(
        THEME,
        doc(vec![section(
            "ch",
            vec![para("ch.a", "First"), para("ch.b", "Second")],
        )]),
    );
    same.include_map
        .insert("ch".into(), "content/ch.json".into());
    let map = same.include_map.clone();
    let mut session = EditSession::open(same).unwrap();
    session.move_sibling("ch.a", SiblingStep::Later).unwrap();
    assert_eq!(session.package().include_map, map);
    let files = session.package().to_file_map().unwrap();
    let chapter = String::from_utf8(files["content/ch.json"].clone()).unwrap();
    let root = String::from_utf8(files["content/root.json"].clone()).unwrap();
    let a = chapter.find("ch.a").unwrap();
    let b = chapter.find("ch.b").unwrap();
    assert!(b < a, "{chapter}");
    assert!(!root.contains("ch.a"), "{root}");
    assert!(!root.contains("ch.b"), "{root}");
    assert_matches(&session);
}

#[test]
fn code_block_swaps_without_merging() {
    let source = CodeBlockValue::Text("let n = 1;".into());
    let mut session = open_theme(
        &code_theme(),
        doc(vec![
            para("before", "Before"),
            SemanticNode {
                id: "src".into(),
                role: "code_block".into(),
                preserve_whitespace: Some(true),
                content: NodeContent::CodeBlock(source),
                ..Default::default()
            },
            SemanticNode {
                id: "name".into(),
                role: "form_field".into(),
                content: NodeContent::FormField(FormFieldSpec {
                    kind: FormFieldKind::Text,
                    value: "Ada".into(),
                    placeholder: None,
                    width: Some(Pt(120_000)),
                    height: Some(Pt(24_000)),
                    lines: None,
                    max_length: None,
                    required: false,
                }),
                ..Default::default()
            },
            para("after", "After"),
        ]),
    );
    session.move_sibling("before", SiblingStep::Later).unwrap();
    assert_eq!(
        child_ids(&session, "root"),
        ["src", "before", "name", "after"]
    );
    assert_eq!(session.node_text("before"), Some("Before"));
    match &find_node(&session.package().root, "src").unwrap().content {
        NodeContent::CodeBlock(CodeBlockValue::Text(text)) => assert_eq!(text, "let n = 1;"),
        other => panic!("src is {other:?}"),
    }
    match &find_node(&session.package().root, "name").unwrap().content {
        NodeContent::FormField(spec) => assert_eq!(spec.value, "Ada"),
        other => panic!("name is {other:?}"),
    }
    assert_eq!(child_ids(&session, "root").len(), 4);
    session.move_sibling("name", SiblingStep::Earlier).unwrap();
    assert_eq!(
        child_ids(&session, "root"),
        ["src", "name", "before", "after"]
    );
    match &find_node(&session.package().root, "name").unwrap().content {
        NodeContent::FormField(spec) => assert_eq!(spec.value, "Ada"),
        other => panic!("name is {other:?}"),
    }
    assert_matches(&session);
}

#[test]
fn stack_gap_matches_compile_and_nodes_have_no_coordinates() {
    let mut session = open(doc(vec![
        stack(vec![para("a", "One"), para("b", "Two")]),
        para("tail", "After the stack."),
        columns(),
    ]));
    let before = geo(&session, "b").y.0;
    let err = session.set_stack_gap("cols", 4_000).unwrap_err();
    assert!(err.to_string().contains("stack"), "{err}");
    assert!(err.to_string().contains("coordinate"), "{err}");
    let err = session.set_stack_gap("a", 4_000).unwrap_err();
    assert!(err.to_string().contains("stack"), "{err}");
    let err = session.set_stack_gap("pile", -1).unwrap_err();
    assert!(err.to_string().contains("millipoints"), "{err}");
    assert_no_undo(&mut session);
    session.set_stack_gap("pile", 0).unwrap();
    assert_no_undo(&mut session);

    session.set_stack_gap("pile", 20_000).unwrap();
    assert!(geo(&session, "b").y.0 > before);
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(gap_of(&session), 0);
    assert_matches(&session);
    session.redo().unwrap();
    assert_eq!(gap_of(&session), 20_000);
    assert_matches(&session);
    session.set_align_items("pile", Align::End).unwrap();
    assert_matches(&session);
    let json = serde_json::to_value(&session.package().root).unwrap();
    assert!(!has_coord_key(&json), "{json}");

    let packed = session.publish().unwrap();
    let opened = EditSession::open(k2f_package::unpack_bytes(&packed).unwrap()).unwrap();
    assert_eq!(gap_of(&opened), 20_000);
    assert_eq!(align_of(&opened), Align::End);
    assert!(geo(&opened, "b").y.0 > geo(&opened, "a").y.0);
    assert_matches(&opened);
    let opened_json = serde_json::to_value(&opened.package().root).unwrap();
    assert!(!has_coord_key(&opened_json), "{opened_json}");
}

fn gap_of(session: &EditSession) -> i64 {
    match &find_node(&session.package().root, "pile").unwrap().layout {
        Some(LayoutHint::Stack { gap, .. }) => *gap,
        other => panic!("pile layout is {other:?}"),
    }
}

fn align_of(session: &EditSession) -> Align {
    match &find_node(&session.package().root, "pile").unwrap().layout {
        Some(LayoutHint::Stack { align_items, .. }) => *align_items,
        other => panic!("pile layout is {other:?}"),
    }
}
