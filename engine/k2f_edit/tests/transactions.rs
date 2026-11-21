mod common;

use common::{
    cafe_package, compile_like, decomposed_body_package, emphasis_package, emphasis_sentence,
    include_package, letter_package, missing_glyph_package, nfd_asset_package,
    running_blocks_package,
};
use k2f_core::{find_in_trees, NodeContent, TableDataSource};
use k2f_edit::{BytePos, Caret, CharPos, EditSession};
use k2f_layout::compile_outcome;

fn modifiers(session: &EditSession, id: &str) -> Vec<[usize; 2]> {
    find_in_trees(
        &session.package().root,
        &session.package().manifest.running_blocks,
        id,
    )
    .unwrap()
    .modifiers
    .iter()
    .map(|m| m.range)
    .collect()
}

fn assert_saved_geometry(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
}

#[test]
fn insert_and_delete_move_emphasis_and_match_compile() {
    let mut session = EditSession::open(emphasis_package()).unwrap();
    let sentence = emphasis_sentence();
    let start = sentence.find("five").unwrap();
    let end = start + "five dozen".len();
    assert_eq!(modifiers(&session, "body"), vec![[start, end]]);

    let inside = start + "five".len();
    let caret = session.insert_bytes("body", BytePos(inside), "X").unwrap();
    let text = session.node_text("body").unwrap();
    assert_eq!(&text[start..end + 1], "fiveX dozen");
    assert_eq!(modifiers(&session, "body"), vec![[start, end + 1]]);
    assert_eq!(
        caret.char_index,
        CharPos(text[..inside + 1].chars().count())
    );
    assert_saved_geometry(&session);

    let before = session.geometry().clone();
    let before_text = text.to_string();
    session.undo().unwrap();
    assert!(session.caret().is_none());
    assert_eq!(session.node_text("body"), Some(sentence));
    assert_eq!(modifiers(&session, "body"), vec![[start, end]]);
    assert_ne!(session.geometry(), &before);
    assert_saved_geometry(&session);
    session.redo().unwrap();
    assert_eq!(
        session.caret().map(|c| c.char_index),
        Some(caret.char_index)
    );
    assert_eq!(session.node_text("body"), Some(before_text.as_str()));
    assert_eq!(session.geometry(), &before);

    session.undo().unwrap();
    session.insert_bytes("body", BytePos(0), "Q").unwrap();
    assert!(session.redo().is_err(), "a new edit drops the redo stack");
    session.undo().unwrap();
    session
        .delete_bytes("body", BytePos(start), BytePos(end))
        .unwrap();
    assert!(modifiers(&session, "body").is_empty());
    assert!(!session.node_text("body").unwrap().contains("five dozen"));
    assert_saved_geometry(&session);
}

#[test]
fn combining_mark_commits_nfc_with_aligned_caret() {
    let mut session = EditSession::open(cafe_package()).unwrap();
    let caret = session
        .insert_bytes("body", BytePos(4), "\u{0301}")
        .unwrap();
    let text = session.node_text("body").unwrap();
    assert_eq!(text, "caf\u{00e9}");
    assert_eq!(modifiers(&session, "body"), vec![[3, text.len()]]);
    let byte = caret.byte_in(text).unwrap();
    assert!(text.is_char_boundary(byte.0));
    assert_eq!(caret.char_index, CharPos(text[..byte.0].chars().count()));
    assert_eq!(caret.char_index, CharPos(text.chars().count()));
    assert_saved_geometry(&session);
}

#[test]
fn rejected_byte_does_not_change_state() {
    let mut session = EditSession::open(cafe_package()).unwrap();
    session
        .insert_bytes("body", BytePos(4), "\u{0301}")
        .unwrap();
    let text = session.node_text("body").unwrap().to_string();
    let geometry = session.geometry().clone();
    let err = session.insert_bytes("body", BytePos(4), "x").unwrap_err();
    assert!(err.to_string().contains("char boundary"), "{err}");
    assert_eq!(session.node_text("body"), Some(text.as_str()));
    assert_eq!(session.geometry(), &geometry);
}

#[test]
fn preedit_stays_out_of_the_package() {
    let session = EditSession::open(emphasis_package()).unwrap();
    let before = session.node_text("body").unwrap().to_string();
    let geometry = session.geometry().clone();
    let caret = Caret {
        node_id: "body".into(),
        char_index: CharPos(0),
    };
    let preview = session.preview_preedit(&caret, "ZZ").unwrap();
    assert_eq!(session.node_text("body"), Some(before.as_str()));
    assert_eq!(session.geometry(), &geometry);
    assert_ne!(preview.geometry, geometry);
    assert!(!before.contains("ZZ"));
}

#[test]
fn insert_in_header_keeps_include_map_and_matches_compile() {
    let mut session = EditSession::open(running_blocks_package()).unwrap();
    session.insert_bytes("hdr", BytePos(0), "X").unwrap();
    assert_eq!(
        session.node_text("hdr"),
        Some("XPage {{page_current}} of {{page_total}}")
    );
    assert_saved_geometry(&session);

    let mut included = EditSession::open(include_package()).unwrap();
    included.insert_bytes("ch01", BytePos(0), "Q").unwrap();
    assert_eq!(
        included
            .package()
            .include_map
            .get("ch01")
            .map(String::as_str),
        Some("content/ch01.json")
    );
    assert_saved_geometry(&included);
}

#[test]
fn missing_glyph_insert_restores_the_letter() {
    let mut session = EditSession::open(letter_package()).unwrap();
    let before = session.node_text("p1").unwrap().to_string();
    let geometry = session.geometry().clone();
    let err = match session.insert_bytes("p1", BytePos(0), "字") {
        Err(err) => err.to_string(),
        Ok(_) => panic!("Roboto has no U+5B57"),
    };
    assert!(err.contains("FONT_MISSING_GLYPH"), "{err}");
    assert!(err.contains("no OS fallback"), "{err}");
    assert_eq!(session.node_text("p1"), Some(before.as_str()));
    assert_eq!(session.geometry(), &geometry);
    assert!(session.undo().is_err());
}

#[test]
fn missing_glyph_matches_compile_and_names_no_os_fallback() {
    let package = missing_glyph_package();
    let manifest = package.engine_manifest();
    let theme = package.theme_json.clone();
    let fonts = package.fonts.clone();
    let session_err = match EditSession::open(package) {
        Err(err) => err.to_string(),
        Ok(_) => panic!("missing glyph should not open"),
    };
    let compile_err = match compile_outcome(manifest, &theme, &fonts, None) {
        Err(err) => err,
        Ok(_) => panic!("missing glyph should not compile"),
    };
    assert_eq!(session_err, compile_err);
    assert!(session_err.contains("FONT_MISSING_GLYPH"), "{session_err}");
    assert!(session_err.contains("no OS fallback"), "{session_err}");
    assert!(session_err.contains('字'), "{session_err}");
}

#[test]
fn undo_delete_restores_the_same_bytes() {
    let mut session = EditSession::open(emphasis_package()).unwrap();
    let before = session.geometry().clone();
    let sentence = emphasis_sentence();
    let start = sentence.find("five").unwrap();
    session
        .delete_bytes("body", BytePos(start), BytePos(start + "five".len()))
        .unwrap();
    assert!(!session.node_text("body").unwrap().contains("five"));
    session.undo().unwrap();
    assert_eq!(session.node_text("body"), Some(sentence));
    assert_eq!(
        modifiers(&session, "body"),
        vec![[start, start + "five dozen".len()]]
    );
    assert_eq!(session.geometry(), &before);
    assert_saved_geometry(&session);
}

#[test]
fn open_stores_nfc_and_preedit_keeps_the_combining_mark() {
    let session = EditSession::open(decomposed_body_package()).unwrap();
    assert_eq!(session.node_text("body"), Some("caf\u{00e9}"));
    assert_saved_geometry(&session);

    let cafe = EditSession::open(cafe_package()).unwrap();
    let before = cafe.node_text("body").unwrap().to_string();
    let caret = Caret {
        node_id: "body".into(),
        char_index: CharPos(4),
    };
    let preview = cafe.preview_preedit(&caret, "\u{0301}").unwrap();
    assert_eq!(cafe.node_text("body"), Some(before.as_str()));
    let mut committed = EditSession::open(cafe_package()).unwrap();
    committed
        .insert_bytes("body", BytePos(4), "\u{0301}")
        .unwrap();
    assert_eq!(committed.node_text("body"), Some("caf\u{00e9}"));
    assert_ne!(
        preview.geometry,
        *committed.geometry(),
        "pre-edit stays decomposed until commit"
    );
}

#[test]
fn nfd_asset_cells_expand_in_the_session_and_match_compile() {
    let session = EditSession::open(nfd_asset_package()).unwrap();
    assert_saved_geometry(&session);
    assert_eq!(session.node_text("cell"), Some("caf\u{00e9}"));
    let sheet = find_in_trees(
        &session.package().root,
        &session.package().manifest.running_blocks,
        "sheet",
    )
    .unwrap();
    let NodeContent::Table(spec) = &sheet.content else {
        panic!("sheet is not a table");
    };
    assert!(
        matches!(spec.data, TableDataSource::Inline { .. }),
        "the live session keeps the asset table expanded"
    );
    assert_eq!(
        session.table_asset_path("sheet"),
        Some("assets/data/rows.json")
    );
    let raw = std::str::from_utf8(
        session
            .package()
            .assets
            .get("assets/data/rows.json")
            .unwrap(),
    )
    .unwrap();
    assert!(
        raw.contains('\u{0301}'),
        "asset bytes stay decomposed until publish"
    );
    assert!(!raw.contains('\u{00e9}'));
}

#[test]
fn newline_does_not_enter_the_paragraph() {
    let mut session = EditSession::open(letter_package()).unwrap();
    let text = session.node_text("p1").unwrap().to_string();
    session.place_caret(
        Caret {
            node_id: "p1".into(),
            char_index: CharPos(0),
        },
        false,
    );
    let layouts = session.relayout_count();
    session.insert_text("\n").unwrap();
    session.insert_text("a\nb").unwrap();
    assert_eq!(session.node_text("p1").unwrap(), text);
    assert_eq!(session.relayout_count(), layouts);
}

#[test]
fn preedit_replaces_a_selection_without_touching_state_a() {
    let mut session = EditSession::open(letter_package()).unwrap();
    let text = session.node_text("p1").unwrap().to_string();
    session.place_caret(
        Caret {
            node_id: "p1".into(),
            char_index: CharPos(0),
        },
        false,
    );
    session.move_grapheme(false, true);
    let selected = session.selected_text().unwrap();
    assert!(!selected.is_empty());
    session.set_preedit("Q").unwrap();
    assert_eq!(session.node_text("p1").unwrap(), text);
    let shown = session.shown_text("p1").unwrap();
    assert!(shown.starts_with('Q'), "{shown}");
    assert_eq!(
        shown.chars().count(),
        text.chars().count() - selected.chars().count() + 1
    );
    session.commit_preedit().unwrap();
    let after = session.node_text("p1").unwrap();
    assert!(after.starts_with('Q'), "{after}");
    assert_eq!(
        after.chars().count(),
        text.chars().count() - selected.chars().count() + 1
    );
    assert!(session.matches_compile().unwrap());
}
