mod common;

use common::{
    auto_grid_package, break_inside_package, compile_like, fr_grid_package, header_table_package,
    keep_role_package, list_item, numbered_list_package, paged_header_package, repeated_pages,
};
use k2f_core::{GeometryNode, GlyphPosition, ListMarkerType};
use k2f_edit::{dirty_range, BytePos, DirtyRange, EditSession, EditTxn};

fn assert_matches(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
}

fn find_geo<'a>(node: &'a GeometryNode, id: &str) -> Option<&'a GeometryNode> {
    if node.id == id {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_geo(child, id))
}

fn geo<'a>(session: &'a EditSession, id: &str) -> &'a GeometryNode {
    session
        .geometry()
        .pages
        .iter()
        .find_map(|page| find_geo(&page.root, id))
        .unwrap_or_else(|| panic!("missing {id}"))
}

fn page_of(session: &EditSession, id: &str) -> Option<usize> {
    session
        .geometry()
        .pages
        .iter()
        .position(|page| find_geo(&page.root, id).is_some())
}

fn pages_with(session: &EditSession, id: &str) -> usize {
    session
        .geometry()
        .pages
        .iter()
        .filter(|page| find_geo(&page.root, id).is_some())
        .count()
}

fn marker_glyphs(session: &EditSession, id: &str) -> Vec<u32> {
    geo(session, id)
        .glyphs
        .iter()
        .filter(|glyph| glyph.cluster == GlyphPosition::CLUSTER_NOT_SOURCE)
        .map(|glyph| glyph.glyph_id)
        .collect()
}

fn glyph_ids(session: &EditSession, id: &str) -> Vec<u32> {
    geo(session, id)
        .glyphs
        .iter()
        .map(|glyph| glyph.glyph_id)
        .collect()
}

fn node_ids(range: DirtyRange) -> Vec<String> {
    match range {
        DirtyRange::Nodes(ids) => ids,
        DirtyRange::Skip => panic!("expected dirty nodes"),
    }
}

#[test]
fn text_edit_dirties_only_that_node_and_matches_compile() {
    let mut session = EditSession::open(repeated_pages(4)).unwrap();
    session.insert_bytes("p1", BytePos(0), "Q").unwrap();
    let ids = node_ids(dirty_range(
        &session.package().root,
        &EditTxn::Text {
            node_id: "p1".into(),
        },
    ));
    assert_eq!(ids, vec!["p1".to_string()]);
    assert_eq!(session.pagination_recomputed(), 1);
    assert_matches(&session);
}

#[test]
fn auto_track_edit_dirties_the_whole_grid_and_matches_compile() {
    let mut session = EditSession::open(auto_grid_package()).unwrap();
    let before = geo(&session, "value").width.0;
    session
        .insert_bytes("label", BytePos(0), "Wider label ")
        .unwrap();
    let ids = node_ids(dirty_range(
        &session.package().root,
        &EditTxn::Text {
            node_id: "label".into(),
        },
    ));
    for id in ["sheet", "label", "value"] {
        assert!(ids.iter().any(|got| got == id), "{ids:?}");
    }
    assert!(geo(&session, "value").width.0 < before);
    assert_matches(&session);
}

#[test]
fn fr_track_shrinks_when_the_preceding_row_grows_and_matches_compile() {
    let mut session = EditSession::open(fr_grid_package()).unwrap();
    let before = geo(&session, "bot").height.0;
    let end = session.node_text("top").unwrap().len();
    session
        .insert_bytes("top", BytePos(end), "\nSecond")
        .unwrap();
    let ids = node_ids(dirty_range(
        &session.package().root,
        &EditTxn::Text {
            node_id: "top".into(),
        },
    ));
    assert!(ids.iter().any(|id| id == "bot"), "{ids:?}");
    assert!(geo(&session, "bot").height.0 < before);
    assert_matches(&session);
}

#[test]
fn list_insert_and_remove_rebuild_later_markers_and_match_compile() {
    let mut session = EditSession::open(numbered_list_package()).unwrap();
    let height = geo(&session, "li1").height.0;
    let marker = marker_glyphs(&session, "li1");
    session
        .insert_list_item("root", 1, list_item("mid", "Mid"))
        .unwrap();
    let ids = node_ids(dirty_range(
        &session.package().root,
        &EditTxn::List {
            list_id: "list_a".into(),
            from_id: "mid".into(),
        },
    ));
    assert!(!ids.iter().any(|id| id == "li0"), "{ids:?}");
    for id in ["mid", "li1", "li2"] {
        assert!(ids.iter().any(|got| got == id), "{ids:?}");
    }
    assert_eq!(geo(&session, "li1").height.0, height);
    assert_ne!(marker_glyphs(&session, "li1"), marker);
    assert!(session.pagination_recomputed() >= 3);
    assert_matches(&session);

    let marker = marker_glyphs(&session, "li2");
    session.remove_list_item("mid").unwrap();
    let ids = node_ids(dirty_range(
        &session.package().root,
        &EditTxn::List {
            list_id: "list_a".into(),
            from_id: "li1".into(),
        },
    ));
    assert!(ids.iter().any(|id| id == "li2"), "{ids:?}");
    assert_ne!(marker_glyphs(&session, "li2"), marker);
    assert_matches(&session);
}

#[test]
fn same_height_marker_change_does_not_stop_on_zero_height_delta() {
    let mut session = EditSession::open(numbered_list_package()).unwrap();
    let height = geo(&session, "li1").height.0;
    let y = geo(&session, "li1").y.0;
    let marker = marker_glyphs(&session, "li1");
    session
        .set_list_marker("li0", ListMarkerType::Bullet)
        .unwrap();
    let ids = node_ids(dirty_range(
        &session.package().root,
        &EditTxn::List {
            list_id: "list_a".into(),
            from_id: "li0".into(),
        },
    ));
    for id in ["li0", "li1", "li2"] {
        assert!(ids.iter().any(|got| got == id), "{ids:?}");
    }
    assert_eq!(geo(&session, "li1").height.0, height);
    assert_eq!(geo(&session, "li1").y.0, y);
    assert_ne!(marker_glyphs(&session, "li1"), marker);
    assert!(
        session.pagination_recomputed() >= 3,
        "stopped after the edited item; later marker reused"
    );
    assert_matches(&session);
}

#[test]
fn page_number_changes_when_a_later_page_grows_and_matches_compile() {
    let mut session = EditSession::open(paged_header_package(4)).unwrap();
    let before = glyph_ids(&session, "hdr");
    let pages = session.geometry().pages.len();
    let end = session.node_text("p3").unwrap().len();
    session.insert_bytes("p3", BytePos(end), "\nMore").unwrap();
    assert!(session.geometry().pages.len() > pages);
    assert_ne!(glyph_ids(&session, "hdr"), before);
    assert!(
        session.pagination_recomputed() < 4,
        "prefix pages were placed again"
    );
    assert_matches(&session);
}

#[test]
fn form_value_skips_layout() {
    let mut session = EditSession::open(common::form_package()).unwrap();
    assert!(matches!(
        dirty_range(&session.package().root, &EditTxn::Form),
        DirtyRange::Skip
    ));
    assert!(matches!(
        dirty_range(
            &session.package().root,
            &EditTxn::Text {
                node_id: "name".into(),
            }
        ),
        DirtyRange::Skip
    ));
    let pages = session.geometry().clone();
    let layouts = session.relayout_count();
    session.write_node_text("name", "Grace").unwrap();
    assert_eq!(session.relayout_count(), layouts);
    assert_eq!(session.geometry(), &pages);
    session.relayout().unwrap();
    assert_matches(&session);
}

#[test]
fn role_change_dirties_the_following_flow_and_matches_compile() {
    let mut session = EditSession::open(keep_role_package()).unwrap();
    let height = geo(&session, "head").height.0;
    let pages = session.geometry().pages.len();
    let header = glyph_ids(&session, "hdr");
    session.set_role("head", "h1", None).unwrap();
    let ids = node_ids(dirty_range(
        &session.package().root,
        &EditTxn::Role {
            node_id: "head".into(),
        },
    ));
    for id in ["head", "mate", "tail"] {
        assert!(ids.iter().any(|got| got == id), "{ids:?}");
    }
    assert!(!ids.iter().any(|id| id == "pad"), "{ids:?}");
    assert_eq!(geo(&session, "head").height.0, height);
    assert_eq!(page_of(&session, "head"), page_of(&session, "mate"));
    assert!(session.geometry().pages.len() > pages);
    assert_ne!(glyph_ids(&session, "hdr"), header);
    assert_matches(&session);
}

#[test]
fn column_text_edit_matches_compile() {
    let mut session = EditSession::open(common::columns_package()).unwrap();
    session.insert_bytes("c0", BytePos(0), "Q").unwrap();
    let ids = node_ids(dirty_range(
        &session.package().root,
        &EditTxn::Text {
            node_id: "c0".into(),
        },
    ));
    assert_eq!(ids, vec!["c0".to_string()]);
    assert_matches(&session);
}

#[test]
fn table_header_repeats_after_a_cell_edit_and_matches_compile() {
    let mut session = EditSession::open(header_table_package()).unwrap();
    assert!(
        pages_with(&session, "h") >= 2,
        "setup: header should repeat, pages {}",
        session.geometry().pages.len()
    );
    session.insert_bytes("b3", BytePos(0), "X").unwrap();
    let ids = node_ids(dirty_range(
        &session.package().root,
        &EditTxn::Text {
            node_id: "b3".into(),
        },
    ));
    for id in ["sheet", "h", "b3"] {
        assert!(ids.iter().any(|got| got == id), "{ids:?}");
    }
    assert!(pages_with(&session, "h") >= 2);
    assert_matches(&session);
}

#[test]
fn break_inside_avoid_moves_as_a_whole_and_matches_compile() {
    let mut session = EditSession::open(break_inside_package()).unwrap();
    assert_eq!(page_of(&session, "lead"), page_of(&session, "tall"));
    let end = session.node_text("lead").unwrap().len();
    session.insert_bytes("lead", BytePos(end), "\nTwo").unwrap();
    assert_ne!(page_of(&session, "lead"), page_of(&session, "tall"));
    assert_eq!(pages_with(&session, "tall"), 1);
    assert_matches(&session);
}
