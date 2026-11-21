mod common;

use std::fs;
use std::path::PathBuf;

use common::{
    auto_table_package, chinese_package, columns_package, compile_like, cross_page_package,
    emphasis_package, form_package, fr_table_package, include_package, keep_with_next_package,
    letter_golden_path, letter_package, list_package, load_example, repeated_pages,
    running_blocks_package,
};
use k2f_core::{find_in_trees, GeometryNode, LockFile, NodeContent, TableDataSource};
use k2f_edit::{BytePos, Caret, CharPos, EditSession};
use k2f_layout::compile_outcome;

fn assert_matches(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
    assert!(!session.geometry().pages.is_empty());
}

fn has_cluster(node: &GeometryNode, cluster: u32) -> bool {
    node.glyphs.iter().any(|glyph| glyph.cluster == cluster)
        || node
            .children
            .iter()
            .any(|child| has_cluster(child, cluster))
}

#[test]
fn empty_session_matches_compile_on_shared_fixtures() {
    let letter = EditSession::open(letter_package()).unwrap();
    assert_matches(&letter);
    assert!(
        letter
            .geometry()
            .pages
            .iter()
            .any(|page| has_cluster(&page.root, 1)),
        "glyph clusters are character indexes"
    );
    let golden: LockFile =
        serde_json::from_str(&fs::read_to_string(letter_golden_path()).unwrap()).unwrap();
    let compiled = compile_outcome(
        letter.engine_manifest(),
        letter.theme_json(),
        letter.fonts(),
        None,
    )
    .unwrap();
    assert_eq!(compiled.lock.geometry, golden.geometry);
    assert_eq!(compiled.lock.render_plan, golden.render_plan);
    assert_eq!(compiled.lock.content_hash, golden.content_hash);
    let value = serde_json::to_value(&compiled.lock).unwrap();
    let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "appearance_hash".to_string(),
            "content_hash".to_string(),
            "engine_commit_sha".to_string(),
            "engine_version".to_string(),
            "geometry".to_string(),
            "render_plan".to_string(),
        ]
    );
    let lock_json = serde_json::to_string(&compiled.lock).unwrap();
    assert!(!lock_json.contains("text_cache"));
    assert!(!lock_json.contains("EditSession"));

    let chinese = EditSession::open(chinese_package()).unwrap();
    assert_eq!(chinese.geometry().pages.len(), 1);
    assert!(chinese
        .geometry()
        .pages
        .iter()
        .any(|page| has_cluster(&page.root, 1)));
    assert_matches(&chinese);

    let emphasis = EditSession::open(emphasis_package()).unwrap();
    assert_eq!(emphasis.geometry().pages.len(), 1);
    assert_matches(&emphasis);

    let cross = EditSession::open(cross_page_package()).unwrap();
    assert!(
        cross.geometry().pages.len() >= 2,
        "pages {}",
        cross.geometry().pages.len()
    );
    assert_matches(&cross);

    let ten = EditSession::open(repeated_pages(10)).unwrap();
    assert!(
        ten.geometry().pages.len() >= 8,
        "{}",
        ten.geometry().pages.len()
    );
    assert_matches(&ten);

    let fifty = EditSession::open(repeated_pages(50)).unwrap();
    assert!(
        fifty.geometry().pages.len() >= 40,
        "{}",
        fifty.geometry().pages.len()
    );
    assert_matches(&fifty);

    for package in [
        keep_with_next_package(),
        columns_package(),
        fr_table_package(),
        list_package(),
        running_blocks_package(),
        include_package(),
        form_package(),
    ] {
        let include = package.include_map.clone();
        let session = EditSession::open(package).unwrap();
        assert_eq!(session.package().include_map, include);
        assert_matches(&session);
    }
}

#[test]
fn auto_table_is_rejected_the_same_way_as_compile() {
    let package = auto_table_package();
    let manifest = package.engine_manifest();
    let theme = package.theme_json.clone();
    let fonts = package.fonts.clone();
    let session_err = match EditSession::open(package) {
        Err(err) => err.to_string(),
        Ok(_) => panic!("auto table should not open"),
    };
    let compile_err = match compile_outcome(manifest, &theme, &fonts, None) {
        Err(err) => err,
        Ok(_) => panic!("auto table should not compile"),
    };
    assert_eq!(session_err, compile_err);
    assert!(session_err.contains("auto"), "{session_err}");
}

fn assert_asset_table(session: &EditSession, id: &str, source: &str) {
    let node = find_in_trees(
        &session.package().root,
        &session.package().manifest.running_blocks,
        id,
    )
    .unwrap_or_else(|| panic!("missing {id}"));
    match &node.content {
        NodeContent::Table(spec) => match &spec.data {
            TableDataSource::Inline { rows } => {
                assert!(
                    rows.iter()
                        .flatten()
                        .any(|cell| matches!(cell.content, NodeContent::Text(_))),
                    "{id} expanded without a text cell"
                );
            }
            TableDataSource::Asset { .. } => {
                panic!("{id} is still an asset pointer; the live session keeps rows expanded")
            }
        },
        _ => panic!("{id} is not a table"),
    }
    assert_eq!(session.table_asset_path(id), Some(source));
    assert!(
        session.package().assets.contains_key(source),
        "missing {source}"
    );
}

#[test]
fn published_invoice_backspace_keeps_the_asset_table() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/published/invoice.K2F");
    let bytes = fs::read(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let package = k2f_package::unpack_bytes(&bytes).unwrap();
    let mut session = EditSession::open(package).unwrap();
    assert_matches(&session);
    session.place_caret(
        Caret {
            node_id: "invoice.details".into(),
            char_index: CharPos(1),
        },
        false,
    );
    session
        .backspace()
        .unwrap_or_else(|err| panic!("backspace: {err}"));
    assert_eq!(
        session.node_text("invoice.details"),
        Some("ate: 15 Dec 2025\nBill To: TechInnovate Inc.\nCurrency: USD")
    );
    assert_asset_table(&session, "invoice.table", "assets/data/invoice_data.json");
    assert_matches(&session);
}

#[test]
fn real_examples_match_compile() {
    for name in ["form_application", "invoice", "contract"] {
        let package = load_example(name);
        let include = package.include_map.clone();
        let mut session = EditSession::open(package).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert_eq!(session.package().include_map, include, "{name}");
        assert_matches(&session);
        if name == "invoice" {
            session.place_caret(
                Caret {
                    node_id: "invoice.header".into(),
                    char_index: CharPos(1),
                },
                false,
            );
            session
                .backspace()
                .unwrap_or_else(|err| panic!("backspace: {err}"));
            assert_eq!(
                session.node_text("invoice.header"),
                Some("TATEMENT #2025-001")
            );
            assert_asset_table(&session, "invoice.table", "assets/data/invoice_data.json");
            assert_matches(&session);
            session.undo().unwrap();
            assert_eq!(
                session.node_text("invoice.header"),
                Some("STATEMENT #2025-001")
            );
            assert_asset_table(&session, "invoice.table", "assets/data/invoice_data.json");
            assert_matches(&session);
        }
        if name == "contract" {
            session
                .insert_bytes("contract.signatures.client_date_label", BytePos(0), "X")
                .unwrap_or_else(|err| panic!("insert: {err}"));
            assert_eq!(
                session.node_text("contract.signatures.client_date_label"),
                Some("X日期：")
            );
            assert_matches(&session);
            session.undo().unwrap();
            assert_eq!(
                session.node_text("contract.signatures.client_date_label"),
                Some("日期：")
            );
            assert_matches(&session);
        }
    }
}
