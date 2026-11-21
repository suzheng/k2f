//! Asset tables stay expanded in the session. Publish collapses a clone.

mod common;

use std::collections::BTreeMap;

use common::{compile_like, doc, manifest, page, para, roboto, THEME};
use k2f_core::{
    find_node, GridTrack, Modifier, NodeContent, Pt, SemanticNode, TableDataSource, TableSpec,
};
use k2f_edit::{dirty_range, Caret, CharPos, DirtyRange, EditSession, EditTxn};
use k2f_package::Package;

const BILL: &str = "assets/data/bill.json";
const OUTER: &str = "assets/data/outer.json";
const INNER: &str = "assets/data/inner.json";
const FONT: &str = "assets/fonts/Roboto-Regular.ttf";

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

fn text_cell(id: &str, text: &str) -> SemanticNode {
    para(id, text)
}

fn emphasized(id: &str, text: &str) -> SemanticNode {
    let mut node = para(id, text);
    node.modifiers.push(Modifier {
        range: [0, text.len()],
        mod_type: "emphasis".into(),
        intent: "strong".into(),
    });
    node
}

fn modifier_ranges(session: &EditSession, id: &str) -> Vec<[usize; 2]> {
    find_node(&session.package().root, id)
        .unwrap_or_else(|| panic!("missing {id}"))
        .modifiers
        .iter()
        .map(|modifier| modifier.range)
        .collect()
}

fn asset_table(id: &str, source: &str, widths: Vec<GridTrack>) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "table".into(),
        content: NodeContent::Table(TableSpec {
            column_widths: widths,
            header_rows: 0,
            gap: 4_000,
            row_gap: None,
            column_gap: None,
            data: TableDataSource::Asset {
                source: source.into(),
            },
        }),
        ..Default::default()
    }
}

fn two_fr() -> Vec<GridTrack> {
    vec![GridTrack::Fr { fr: 1 }, GridTrack::Fr { fr: 1 }]
}

fn rows_json(rows: Vec<Vec<SemanticNode>>) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "rows": rows })).unwrap()
}

fn parse_rows(bytes: &[u8]) -> Vec<Vec<SemanticNode>> {
    let value: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    serde_json::from_value(value["rows"].clone()).unwrap()
}

fn utf8(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn open_table(
    title: &str,
    table: SemanticNode,
    assets: BTreeMap<String, Vec<u8>>,
    theme: &str,
) -> EditSession {
    let manifest = manifest(title, page(420_000, 842_000), doc(vec![table]));
    let pkg = Package::from_engine_parts(
        title.into(),
        None,
        None,
        manifest,
        theme.to_string(),
        face(),
        assets,
    )
    .unwrap_or_else(|err| panic!("package: {err}"));
    EditSession::open(pkg).unwrap_or_else(|err| panic!("open: {err}"))
}

fn bill_assets() -> BTreeMap<String, Vec<u8>> {
    let mut assets = BTreeMap::new();
    assets.insert(
        BILL.into(),
        rows_json(vec![vec![
            emphasized("bill.item", "Item"),
            text_cell("bill.qty", "10"),
        ]]),
    );
    assets
}

fn bill_session() -> EditSession {
    open_table(
        "bill",
        asset_table("bill.table", BILL, two_fr()),
        bill_assets(),
        THEME,
    )
}

fn inline_rows(session: &EditSession, id: &str) -> Vec<Vec<SemanticNode>> {
    let node = find_node(&session.package().root, id).unwrap_or_else(|| panic!("missing {id}"));
    match &node.content {
        NodeContent::Table(spec) => match &spec.data {
            TableDataSource::Inline { rows } => rows.clone(),
            TableDataSource::Asset { .. } => panic!("{id} is still an asset pointer"),
        },
        _ => panic!("{id} is not a table"),
    }
}

fn assert_inline(session: &EditSession, id: &str) {
    assert!(!inline_rows(session, id).is_empty(), "{id}");
}

fn assert_pointer(root: &SemanticNode, id: &str, source: &str) {
    let node = find_node(root, id).unwrap_or_else(|| panic!("missing {id}"));
    match &node.content {
        NodeContent::Table(spec) => match &spec.data {
            TableDataSource::Asset { source: got } => assert_eq!(got, source),
            TableDataSource::Inline { .. } => panic!("{id} was written inline into the root"),
        },
        _ => panic!("{id} is not a table"),
    }
}

fn column_widths(root: &SemanticNode, id: &str) -> Vec<GridTrack> {
    let node = find_node(root, id).unwrap();
    match &node.content {
        NodeContent::Table(spec) => spec.column_widths.clone(),
        _ => panic!("{id} is not a table"),
    }
}

fn face() -> BTreeMap<String, Vec<u8>> {
    let mut fonts = BTreeMap::new();
    fonts.insert(FONT.into(), roboto());
    fonts
}

fn theme_with_math() -> String {
    THEME.replacen(
        "\"table\":",
        "\"math\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \"table\":",
        1,
    )
}

#[test]
fn asset_cell_insert_undo_publish_and_reopen() {
    let mut session = bill_session();
    let original = session.package().assets.get(BILL).unwrap().clone();
    assert_eq!(session.table_asset_path("bill.table"), Some(BILL));
    assert_eq!(session.node_text("bill.item"), Some("Item"));
    assert_inline(&session, "bill.table");
    assert_eq!(column_widths(&session.package().root, "bill.table"), two_fr());

    place(&mut session, "bill.item", 0);
    assert_eq!(modifier_ranges(&session, "bill.item"), vec![[0, 4]]);
    session.insert_text("Q").unwrap();
    assert_eq!(session.node_text("bill.item"), Some("QItem"));
    assert_eq!(modifier_ranges(&session, "bill.item"), vec![[1, 5]]);
    let ids = match dirty_range(
        &session.package().root,
        &EditTxn::Text {
            node_id: "bill.item".into(),
        },
    ) {
        DirtyRange::Nodes(ids) => ids,
        DirtyRange::Skip => panic!("a cell edit must dirty the table"),
    };
    assert!(ids.iter().any(|id| id == "bill.table"));
    assert!(ids.iter().any(|id| id == "bill.item"));
    assert_matches(&session);
    assert_eq!(session.package().assets.get(BILL).unwrap(), &original);

    session.undo().unwrap();
    assert_eq!(session.node_text("bill.item"), Some("Item"));
    assert_eq!(modifier_ranges(&session, "bill.item"), vec![[0, 4]]);
    assert_inline(&session, "bill.table");
    assert_eq!(session.table_asset_path("bill.table"), Some(BILL));
    session.redo().unwrap();
    assert_eq!(session.node_text("bill.item"), Some("QItem"));
    assert_eq!(modifier_ranges(&session, "bill.item"), vec![[1, 5]]);
    assert_eq!(session.package().assets.get(BILL).unwrap(), &original);

    let packed = session.publish().unwrap();
    assert_inline(&session, "bill.table");
    assert_eq!(session.node_text("bill.item"), Some("QItem"));
    assert!(utf8(session.package().assets.get(BILL).unwrap()).contains("QItem"));

    let pkg = k2f_package::unpack_bytes(&packed).unwrap();
    assert_pointer(&pkg.root, "bill.table", BILL);
    assert_eq!(column_widths(&pkg.root, "bill.table"), two_fr());
    let root = serde_json::to_string(&pkg.root).unwrap();
    assert!(!root.contains("bill.item"), "{root}");
    assert!(!root.contains("bill.qty"), "{root}");
    let saved = utf8(pkg.assets.get(BILL).unwrap());
    assert!(saved.contains("QItem"), "{saved}");
    assert!(saved.contains("\"rows\""), "{saved}");

    let opened = EditSession::open(pkg).unwrap();
    assert_eq!(opened.node_text("bill.item"), Some("QItem"));
    assert_eq!(opened.node_text("bill.qty"), Some("10"));
    assert_eq!(modifier_ranges(&opened, "bill.item"), vec![[1, 5]]);
    assert_eq!(opened.table_asset_path("bill.table"), Some(BILL));
    assert_matches(&opened);

    session.insert_text("Z").unwrap();
    assert_eq!(session.node_text("bill.item"), Some("QZItem"));
    assert_eq!(modifier_ranges(&session, "bill.item"), vec![[2, 6]]);
    assert_inline(&session, "bill.table");
    assert_eq!(session.table_asset_path("bill.table"), Some(BILL));
    let packed_again = session.publish().unwrap();
    assert_inline(&session, "bill.table");
    let again = k2f_package::unpack_bytes(&packed_again).unwrap();
    assert_pointer(&again.root, "bill.table", BILL);
    let again_root = serde_json::to_string(&again.root).unwrap();
    assert!(!again_root.contains("bill.item"), "{again_root}");
    assert!(utf8(again.assets.get(BILL).unwrap()).contains("QZItem"));
    let reopened = EditSession::open(again).unwrap();
    assert_eq!(reopened.node_text("bill.item"), Some("QZItem"));
    assert_eq!(modifier_ranges(&reopened, "bill.item"), vec![[2, 6]]);
    assert_matches(&reopened);
}

#[test]
fn publish_without_edits_keeps_semantic_rows() {
    let mut session = bill_session();
    let live = inline_rows(&session, "bill.table");
    let packed = session.publish().unwrap();
    let pkg = k2f_package::unpack_bytes(&packed).unwrap();
    assert_pointer(&pkg.root, "bill.table", BILL);
    assert_eq!(parse_rows(pkg.assets.get(BILL).unwrap()), live);
}

#[test]
fn insert_text_rejects_non_text_cells_and_keeps_asset_bytes() {
    let mut assets = BTreeMap::new();
    assets.insert(
        OUTER.into(),
        rows_json(vec![
            vec![image("pic")],
            vec![asset_table("nest", INNER, vec![GridTrack::Pt { pt: 80_000 }])],
            vec![math_node("formula", "x")],
        ]),
    );
    assets.insert(INNER.into(), rows_json(vec![vec![text_cell("inner.word", "In")]]));
    let mut session = open_table(
        "mixed",
        asset_table("sheet", OUTER, vec![GridTrack::Pt { pt: 200_000 }]),
        assets,
        &theme_with_math(),
    );
    assert_eq!(session.node_text("inner.word"), Some("In"));
    let before_assets = session.package().assets.clone();
    let before_root = session.package().root.clone();
    for id in ["pic", "nest", "formula"] {
        place(&mut session, id, 0);
        let err = session
            .insert_text("Z")
            .unwrap_err()
            .to_string();
        assert!(err.contains("not text"), "{id}: {err}");
    }
    assert_eq!(session.package().assets, before_assets);
    assert_eq!(session.package().root, before_root);
    assert!(session.undo().is_err(), "a rejected insert records no undo");
    assert_eq!(session.node_text("inner.word"), Some("In"));
}

#[test]
fn nested_asset_table_expands_once_and_collapses_to_both_files() {
    let mut assets = BTreeMap::new();
    assets.insert(
        OUTER.into(),
        rows_json(vec![vec![
            text_cell("out.word", "Out"),
            asset_table("nest", INNER, vec![GridTrack::Fr { fr: 1 }]),
        ]]),
    );
    assets.insert(INNER.into(), rows_json(vec![vec![text_cell("inner.word", "In")]]));
    let mut session = open_table(
        "nested",
        asset_table("sheet", OUTER, two_fr()),
        assets,
        THEME,
    );
    assert_eq!(session.table_asset_path("sheet"), Some(OUTER));
    assert_eq!(session.table_asset_path("nest"), Some(INNER));
    assert_inline(&session, "sheet");
    assert_inline(&session, "nest");

    place(&mut session, "inner.word", 0);
    session.insert_text("QQ").unwrap();
    assert_eq!(session.node_text("inner.word"), Some("QQIn"));
    assert_eq!(session.node_text("out.word"), Some("Out"));
    assert_matches(&session);

    let packed = session.publish().unwrap();
    assert_inline(&session, "nest");
    assert_eq!(session.node_text("inner.word"), Some("QQIn"));

    let pkg = k2f_package::unpack_bytes(&packed).unwrap();
    assert_pointer(&pkg.root, "sheet", OUTER);
    let root = serde_json::to_string(&pkg.root).unwrap();
    assert!(!root.contains("inner.word"), "{root}");
    assert!(!root.contains("nest"), "{root}");
    let outer = utf8(pkg.assets.get(OUTER).unwrap());
    let inner = utf8(pkg.assets.get(INNER).unwrap());
    assert!(outer.contains(INNER), "{outer}");
    assert!(!outer.contains("QQIn"), "{outer}");
    assert!(inner.contains("QQIn"), "{inner}");

    let opened = EditSession::open(pkg).unwrap();
    assert_eq!(opened.node_text("inner.word"), Some("QQIn"));
    assert_eq!(opened.node_text("out.word"), Some("Out"));
    assert_eq!(opened.table_asset_path("nest"), Some(INNER));
    assert_matches(&opened);
}

#[test]
fn a_document_without_an_asset_table_still_types() {
    let pkg = Package::from_engine_parts(
        "plain".into(),
        None,
        None,
        manifest(
            "plain",
            page(420_000, 200_000),
            doc(vec![para("body", "Hi")]),
        ),
        THEME.to_string(),
        face(),
        BTreeMap::new(),
    )
    .unwrap();
    let mut session = EditSession::open(pkg).unwrap();
    assert_eq!(session.table_asset_path("body"), None);
    place(&mut session, "body", 0);
    session.insert_text("!").unwrap();
    assert_eq!(session.node_text("body"), Some("!Hi"));
    assert_matches(&session);
    let packed = session.publish().unwrap();
    let opened = EditSession::open(k2f_package::unpack_bytes(&packed).unwrap()).unwrap();
    assert_eq!(opened.node_text("body"), Some("!Hi"));
    assert_matches(&opened);
}

fn image(id: &str) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "body".into(),
        content: NodeContent::Image {
            src: "assets/images/mark.png".into(),
            width: Pt(20_000),
            height: Pt(20_000),
        },
        ..Default::default()
    }
}

fn math_node(id: &str, tex: &str) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "math".into(),
        content: NodeContent::Math(tex.into()),
        ..Default::default()
    }
}
