mod common;

use common::{compile_like, para, roboto, THEME};
use k2f_core::{
    BreakInside, CanvasMode, LayoutHint, Manifest, NodeContent, PageConfig, Pt, RunningBlockNode,
    RunningBlockPosition, SemanticNode,
};
use k2f_edit::{dirty_range, BytePos, Caret, CharPos, DirtyRange, EditSession, EditTxn};
use k2f_layout::{
    layout_prepared_manifest, layout_with_memory, load_font_library, prepare_manifest_for_layout,
    LayoutContext, LayoutMemory,
};

fn assert_matches(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
}

fn page_of(session: &EditSession, id: &str) -> Option<usize> {
    session.geometry().pages.iter().position(|page| {
        page.root
            .children
            .iter()
            .any(|child| child.id == id || child.children.iter().any(|nested| nested.id == id))
    })
}

#[test]
fn list_items_share_one_text_measure_between_measure_and_arrange() {
    let session = EditSession::open(common::list_package()).unwrap();
    let (hits, misses) = session.measure_stats();
    assert!(
        misses >= 1 && hits >= misses,
        "measure and arrange must share one entry, hits={hits} misses={misses}"
    );
    assert_matches(&session);
}

#[test]
fn same_height_edit_reuses_the_tail_and_matches_compile() {
    let mut session = EditSession::open(common::repeated_pages(50)).unwrap();
    assert_matches(&session);
    let (hits, misses) = session.measure_stats();
    session.insert_bytes("p0", BytePos(0), "X").expect("insert");
    assert_eq!(
        session.pagination_recomputed(),
        1,
        "unchanged pages were placed again"
    );
    let (hits2, misses2) = session.measure_stats();
    assert!(
        misses2 - misses < 8,
        "unedited paragraphs were measured again: {misses}->{misses2}, hits {hits}->{hits2}"
    );
    assert_matches(&session);

    let text = session.node_text("p0").unwrap().to_string();
    session
        .insert_bytes("p0", BytePos(text.len()), "\nSecond line pushes the rest")
        .unwrap();
    assert!(session.pagination_recomputed() > 1);
    let misses3 = session.measure_stats().1;
    assert!(
        misses3 - misses2 < 8,
        "height change remeasured the document: {misses2}->{misses3}"
    );
    assert_matches(&session);
}

fn keep_pair() -> EditSession {
    let line = 14_400;
    let mut fill = para("fill", "One\nTwo");
    fill.break_inside = BreakInside::Avoid;
    let mut head = para("head", "Head");
    head.keep_with_next = true;
    head.break_inside = BreakInside::Avoid;
    let mut mate = para("mate", "Mate");
    mate.break_inside = BreakInside::Avoid;
    let tail = para("tail", "Tail");
    let manifest = Manifest {
        title: "keep-edit".into(),
        canvas_mode: CanvasMode::Paged,
        page_config: PageConfig {
            width: Pt(420_000),
            height: Pt(line * 4 + 20_000),
            margin: [Pt(10_000); 4],
        },
        root: SemanticNode {
            id: "root".into(),
            role: "document".into(),
            content: NodeContent::Container {
                children: vec![fill, head, mate, tail],
            },
            ..Default::default()
        },
        running_blocks: vec![],
    };
    EditSession::open(common::package_with(manifest, THEME, roboto())).unwrap()
}

#[test]
fn keep_with_next_does_not_stop_inside_the_group() {
    let mut session = keep_pair();
    assert_eq!(
        page_of(&session, "head"),
        Some(0),
        "setup: head starts with fill"
    );
    assert_eq!(
        page_of(&session, "mate"),
        Some(0),
        "setup: mate stays with head"
    );
    assert_eq!(
        page_of(&session, "tail"),
        Some(1),
        "setup: tail is on the next page"
    );

    // Grow the second sibling. Resuming only at `mate` would leave `head` on
    // page 0 and push `mate` alone, which is not the keep group's page break.
    session.insert_bytes("mate", BytePos(4), "\nMore").unwrap();
    assert!(
        session.pagination_recomputed() >= 2,
        "checkpoint stopped inside the keep group"
    );
    assert_eq!(page_of(&session, "head"), page_of(&session, "mate"));
    assert_eq!(page_of(&session, "head"), Some(1));
    assert_ne!(page_of(&session, "fill"), page_of(&session, "head"));
    assert_matches(&session);
}

#[test]
fn same_height_edit_inside_keep_group_still_places_the_partner() {
    let mut session = keep_pair();
    session.insert_bytes("mate", BytePos(4), "X").unwrap();
    assert_eq!(
        session.pagination_recomputed(),
        2,
        "same height stopped inside the keep group or redrew the tail"
    );
    assert_eq!(page_of(&session, "head"), page_of(&session, "mate"));
    assert_matches(&session);
}

#[test]
fn caret_motion_and_preedit_do_not_remeasure_the_document() {
    let mut session = EditSession::open(common::repeated_pages(12)).unwrap();
    session.place_caret(
        Caret {
            node_id: "p3".into(),
            char_index: CharPos(1),
        },
        false,
    );
    let stats = session.measure_stats();
    let layouts = session.relayout_count();
    let placed = session.pagination_recomputed();
    session.move_grapheme(false, false);
    assert_eq!(session.measure_stats(), stats);
    assert_eq!(session.relayout_count(), layouts);

    session.set_preedit("abc").unwrap();
    assert_eq!(
        session.node_text("p3"),
        Some("Paragraph 3 stays on its own page.")
    );
    let misses = session.measure_stats().1 - stats.1;
    assert!(misses < 12, "preedit misses {misses}");
    assert_eq!(session.relayout_count(), layouts);
    assert_eq!(session.pagination_recomputed(), placed);
    session.cancel_preedit();
    session.insert_bytes("p3", BytePos(0), "Q").unwrap();
    assert_matches(&session);
}

#[test]
fn column_width_change_invalidates_that_column_only() {
    let left = "The quick brown fox jumps over the lazy dog. ".repeat(40);
    let right = "Pack my box with five dozen liquor jugs. ".repeat(40);
    let columns = SemanticNode {
        id: "cols".into(),
        role: "section".into(),
        layout: Some(LayoutHint::Columns {
            count: 2,
            gap: 8_000,
        }),
        content: NodeContent::Container {
            children: vec![para("c0", &left), para("c1", &right)],
        },
        ..Default::default()
    };
    let mut manifest = Manifest {
        title: "cols".into(),
        canvas_mode: CanvasMode::Paged,
        page_config: PageConfig {
            width: Pt(595_000),
            height: Pt(842_000),
            margin: [Pt(36_000); 4],
        },
        root: SemanticNode {
            id: "root".into(),
            role: "document".into(),
            content: NodeContent::Container {
                children: vec![para("intro", "Intro stays full width."), columns],
            },
            ..Default::default()
        },
        running_blocks: vec![],
    };
    let theme = serde_json::from_str(THEME).unwrap();
    let mut fonts = std::collections::BTreeMap::new();
    fonts.insert("default".into(), roboto());
    let lib = load_font_library(&fonts).unwrap();
    let memory = LayoutMemory::new();
    let narrow = prepare_manifest_for_layout(manifest.clone(), None).unwrap();
    let first = layout_with_memory(&narrow, &lib, &theme, &memory, None, true).unwrap();
    let narrow_h = node_height(&first, "c0");

    if let NodeContent::Container { children } = &mut manifest.root.content {
        if let Some(LayoutHint::Columns { count, .. }) = &mut children[1].layout {
            *count = 3;
        }
    }
    let wide = prepare_manifest_for_layout(manifest, None).unwrap();
    let misses = memory.text_misses();
    let dirty = match dirty_range(
        &wide.root,
        &EditTxn::Columns {
            node_id: "cols".into(),
        },
    ) {
        DirtyRange::Nodes(ids) => ids,
        DirtyRange::Skip => panic!("column change skipped layout"),
    };
    assert!(dirty.iter().any(|id| id == "cols"), "{dirty:?}");
    assert!(!dirty.iter().any(|id| id == "intro"), "{dirty:?}");
    let second = layout_with_memory(&wide, &lib, &theme, &memory, Some(&dirty), true).unwrap();
    let fresh = layout_prepared_manifest(&wide, &LayoutContext::new(&lib, &theme)).unwrap();
    assert_eq!(second.geometry, fresh.geometry);
    assert_eq!(second.render_plan, fresh.render_plan);
    assert_ne!(narrow_h, node_height(&second, "c0"));
    let delta = memory.text_misses() - misses;
    assert!(delta >= 2, "old column width was reused, misses {delta}");
    assert!(
        delta < 8,
        "width change remeasured outside the column, misses {delta}"
    );
    assert_eq!(memory.items_recomputed(), 1);
}

fn node_height(layout: &k2f_layout::SessionLayout, id: &str) -> i128 {
    layout
        .geometry
        .pages
        .iter()
        .find_map(|page| {
            page.root.children.iter().find_map(|child| {
                if child.id == id {
                    Some(child.height.0)
                } else {
                    child
                        .children
                        .iter()
                        .find(|nested| nested.id == id)
                        .map(|nested| nested.height.0)
                }
            })
        })
        .unwrap_or_else(|| panic!("missing node {id}"))
}

#[test]
fn edit_in_the_middle_reuses_the_prefix() {
    let mut session = EditSession::open(common::repeated_pages(50)).unwrap();
    session.insert_bytes("p24", BytePos(0), "Q").unwrap();
    assert_eq!(session.pagination_recomputed(), 1);
    assert_matches(&session);
    session.insert_bytes("p49", BytePos(0), "Z").unwrap();
    assert_eq!(session.pagination_recomputed(), 1);
    assert_matches(&session);
}

#[test]
fn running_header_edit_does_not_replace_body_pages() {
    let mut package = common::repeated_pages(6);
    package.manifest.running_blocks.push(RunningBlockNode {
        position: RunningBlockPosition::Header,
        node: para("hdr", "Page {{page_current}} of {{page_total}}"),
    });
    let mut session = EditSession::open(package).unwrap();
    assert_matches(&session);
    let body_pages = session.geometry().pages.len();
    session.insert_bytes("hdr", BytePos(0), "X").unwrap();
    assert_eq!(
        session.pagination_recomputed(),
        0,
        "a header edit reshaped the body"
    );
    assert_eq!(session.geometry().pages.len(), body_pages);
    assert_matches(&session);

    session
        .insert_bytes("p0", BytePos(0), "\nSecond line")
        .unwrap();
    assert!(session.pagination_recomputed() > 1);
    assert_matches(&session);
}

#[test]
fn form_value_does_not_enter_layout() {
    let mut session = EditSession::open(common::form_package()).unwrap();
    assert_matches(&session);
    let stats = session.measure_stats();
    let layouts = session.relayout_count();
    let pages = session.geometry().clone();
    session.write_node_text("name", "Grace").unwrap();
    assert_eq!(session.node_text("name"), Some("Grace"));
    assert_eq!(session.relayout_count(), layouts);
    assert_eq!(session.measure_stats(), stats);
    assert_eq!(session.geometry(), &pages);
    session.relayout().unwrap();
    let misses = session.measure_stats().1 - stats.1;
    assert!(
        misses < 4,
        "form relayout remeasured the document, misses {misses}"
    );
    assert_matches(&session);
}

#[test]
#[ignore]
fn print_paragraph_edit_p95() {
    let mut session = EditSession::open(common::repeated_pages(50)).unwrap();
    let mut samples = Vec::new();
    for i in 0..21 {
        let started = std::time::Instant::now();
        session.insert_bytes("p0", BytePos(0), "a").unwrap();
        if i > 0 {
            samples.push(started.elapsed());
        }
        let started = std::time::Instant::now();
        session.delete_bytes("p0", BytePos(0), BytePos(1)).unwrap();
        if i > 0 {
            samples.push(started.elapsed());
        }
    }
    samples.sort();
    let index = (samples.len() * 95).div_ceil(100) - 1;
    let p95 = samples[index].as_secs_f64() * 1000.0;
    println!("step4 paragraph_edit_p95_ms={p95:.2} n={}", samples.len());
}
