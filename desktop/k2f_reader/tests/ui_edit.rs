//! Edit / Done and the node popover, on a published invoice and a real form.

mod common;

#[path = "ui_edit/unchanged_raster.rs"]
mod unchanged_raster;

#[path = "ui_edit/reflow_raster.rs"]
mod reflow_raster;

use k2f_paint::OpenedDocument;
use k2f_reader::ui::{Action, ChromeHit, Session};
use k2f_reader::AppState;
use k2f_sdk::Editor;

fn hash_of(bytes: &[u8]) -> String {
    OpenedDocument::open(bytes)
        .unwrap()
        .content_hash()
        .unwrap()
        .to_string()
}

fn doc_hash(session: &Session) -> String {
    session
        .app()
        .unwrap()
        .doc()
        .content_hash()
        .unwrap()
        .to_string()
}

fn click(session: &mut Session, x: f64, y: f64) {
    session.pointer_down(x, y);
    session.pointer_up(x, y);
}

fn place_caret(session: &mut Session, id: &str) {
    let (x, y) = session
        .glyph_click_point(id, 0, false)
        .unwrap_or_else(|| panic!("{id} glyph"));
    click(session, x, y);
}

/// Published invoice on disk, which Save and relock replaces.
fn on_disk(name: &str) -> (Session, std::path::PathBuf) {
    let bytes = common::published_invoice_bytes();
    let path = common::write_k2f(&common::scratch(name), &bytes);
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.set_source_path(Some(path.clone()));
    (session, path)
}

fn find_hit(session: &Session, want: ChromeHit) -> bool {
    let (w, _) = session.scaled_size();
    (0..w).any(|x| session.chrome_hit(x as f64 + 0.5, 28.0) == Some(want))
}

fn box_center(session: &mut Session, id: &str) -> (f64, f64) {
    let b = session
        .app()
        .unwrap()
        .doc()
        .boxes_for(id)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("{id} has no box"));
    session.jump_to_page(b.page);
    let (w, h) = session.scaled_size();
    let view = session.page_view(w, h);
    let cx = (b.x as f64 + b.width as f64 / 2.0) / 1000.0;
    let cy = (b.y as f64 + b.height as f64 / 2.0) / 1000.0;
    view.pt_to_window(cx, cy)
}

#[test]
fn invoice_toolbar_has_edit_not_save() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    assert!(find_hit(&session, ChromeHit::Edit));
    assert!(!find_hit(&session, ChromeHit::Save));
    assert!(!session.is_editing());
    session.toggle_edit();
    assert!(session.is_editing());
    assert!(find_hit(&session, ChromeHit::Edit));
    assert!(!find_hit(&session, ChromeHit::Save));
}

#[test]
fn view_mode_click_does_not_open_popover() {
    let bytes = common::published_invoice_bytes();
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    let (x, y) = box_center(&mut session, "invoice.total");
    click(&mut session, x, y);
    assert!(session.popover_id().is_none());
    assert_eq!(doc_hash(&session), hash_of(&bytes));
}

#[test]
fn text_field_click_places_caret_and_accepts_input() {
    let (mut session, _) = on_disk("edit-caret");
    session.toggle_edit();
    place_caret(&mut session, "invoice.total");
    assert!(
        session.ime_cursor_area().is_some(),
        "the caret is a text input"
    );
    session.type_text("Q");
    assert!(session.body_text("invoice.total").unwrap().starts_with('Q'));
    session.save_body().unwrap();
    let text = session
        .app()
        .unwrap()
        .doc()
        .selection("invoice.total")
        .unwrap()
        .text
        .unwrap();
    assert!(text.starts_with('Q'), "{text}");
    assert!(!session.is_editing());
}

#[test]
fn edit_click_save_relocks_invoice_total() {
    let bytes = common::published_invoice_bytes();
    let before = hash_of(&bytes);
    let (mut session, path) = on_disk("edit-save");
    session.toggle_edit();
    place_caret(&mut session, "invoice.total");
    session.type_text("!");
    session.save_body().unwrap();
    assert!(session.popover_id().is_none());
    assert!(!session.is_editing());
    let doc = session.app().unwrap().doc();
    assert_ne!(doc.content_hash().unwrap(), before);
    let text = doc.selection("invoice.total").unwrap().text.unwrap();
    assert!(text.contains("7,047.00"), "{text}");
    assert!(text.ends_with('!'), "{text}");
    let reopened = AppState::open(&std::fs::read(&path).unwrap()).unwrap();
    let again = reopened
        .doc()
        .selection("invoice.total")
        .unwrap()
        .text
        .unwrap();
    assert!(again.ends_with('!'), "{again}");
    assert_ne!(reopened.doc().content_hash().unwrap(), before);
    let pkg = k2f_package::unpack_bytes(&std::fs::read(&path).unwrap()).unwrap();
    let files = pkg.to_file_map().unwrap();
    let content: String = files
        .iter()
        .filter(|(p, _)| p.starts_with("content/") && p.ends_with(".json"))
        .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
        .collect();
    assert!(
        content.contains("7,047.00!"),
        "content JSON must carry the saved text, got {content}"
    );
}

#[test]
fn save_onto_a_directory_keeps_the_edit() {
    let bytes = common::published_invoice_bytes();
    let before = hash_of(&bytes);
    let dir = common::scratch("edit-dir").join("doc.K2F");
    std::fs::create_dir_all(&dir).unwrap();
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.set_source_path(Some(dir.clone()));
    session.toggle_edit();
    place_caret(&mut session, "invoice.total");
    session.type_text("!");
    assert!(session.save_body().is_err());
    assert!(session.is_editing());
    assert!(session.body_text("invoice.total").unwrap().contains('!'));
    assert_eq!(doc_hash(&session), before);
    assert!(dir.is_dir());
    assert!(!dir.parent().unwrap().join(".doc.K2F.tmp").exists());
}

#[test]
fn done_leaves_the_lock_until_save() {
    let bytes = common::published_invoice_bytes();
    let before = hash_of(&bytes);
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.toggle_edit();
    place_caret(&mut session, "invoice.total");
    session.type_text("Z");
    session.toggle_edit();
    assert!(session.popover_id().is_none());
    assert!(!session.is_editing());
    assert_eq!(doc_hash(&session), before);
    session.toggle_edit();
    assert!(session.body_text("invoice.total").unwrap().contains('Z'));
}

#[test]
fn copy_selection_keeps_role_and_text() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    place_caret(&mut session, "invoice.total");
    let text = session.body_text("invoice.total").unwrap();
    session.run_command(k2f_reader::ui::Command::SelectAll);
    session.run_command(k2f_reader::ui::Command::CopySel);
    session.run_command(k2f_reader::ui::Command::Paste);
    let json = session.body_root_json().unwrap();
    assert!(json.matches("invoice.total").count() >= 1);
    assert!(json.contains(&text), "{json}");
    assert!(session.is_editing(), "copy does not relock or leave edit");
    assert!(session.body_matches_compile().unwrap());
}

#[test]
fn form_field_click_focuses_overlay_not_popover() {
    let bytes = Editor::open_dir(&common::repo_root().join("examples/form_application"))
        .unwrap()
        .save_bytes()
        .unwrap();
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    assert!(find_hit(&session, ChromeHit::Edit));
    assert!(!find_hit(&session, ChromeHit::Save));
    session.toggle_edit();
    assert!(session.is_filling());
    assert!(find_hit(&session, ChromeHit::Save));
    let (x, y) = box_center(&mut session, "app.name");
    click(&mut session, x, y);
    assert!(session.popover_id().is_none());
    assert!(session.fill_editing());
}

#[test]
fn table_cell_click() {
    use k2f_core::{GridTrack, NodeContent, SemanticNode, TableDataSource, TableSpec};

    let cell = |id: &str, text: &str| SemanticNode {
        id: id.into(),
        role: "table_row_cell".into(),
        content: NodeContent::Text(text.into()),
        ..Default::default()
    };
    let mut ed = Editor::open_dir(&common::repo_root().join("templates/blank")).unwrap();
    let table = SemanticNode {
        id: "root.grid".into(),
        role: "table".into(),
        content: NodeContent::Table(TableSpec {
            column_widths: vec![GridTrack::Fr { fr: 1 }, GridTrack::Fr { fr: 1 }],
            header_rows: 0,
            gap: 4_000,
            row_gap: None,
            column_gap: None,
            data: TableDataSource::Inline {
                rows: vec![vec![
                    cell("root.grid.word", "Item"),
                    cell("root.grid.empty", ""),
                ]],
            },
        }),
        ..Default::default()
    };
    let formula = SemanticNode {
        id: "root.formula".into(),
        role: "math".into(),
        content: NodeContent::Math("x".into()),
        ..Default::default()
    };
    ed.insert_node("root", 0, &serde_json::to_string(&table).unwrap())
        .unwrap();
    ed.insert_node("root", 1, &serde_json::to_string(&formula).unwrap())
        .unwrap();
    let bytes = ed.save_bytes().unwrap();
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.toggle_edit();

    let (x, y) = session
        .box_click_point("root.grid.empty")
        .expect("empty cell box");
    click(&mut session, x, y);
    assert_eq!(session.body_caret(), Some(("root.grid.empty".into(), 0)));
    assert!(session.edit_error().is_none(), "{:?}", session.edit_error());
    session.type_text("Q");
    assert_eq!(session.body_text("root.grid.empty").as_deref(), Some("Q"));

    // The cell is an `fr` track, so its center is padding past "Item".
    let (x, y) = session
        .box_click_point("root.grid.word")
        .expect("word cell box");
    click(&mut session, x, y);
    assert_eq!(session.body_caret(), Some(("root.grid.word".into(), 4)));
    assert!(session.edit_error().is_none(), "{:?}", session.edit_error());
    session.type_text("Z");
    assert_eq!(
        session.body_text("root.grid.word").as_deref(),
        Some("ItemZ")
    );

    let (x, y) = session
        .box_click_point("root.formula")
        .expect("formula box");
    click(&mut session, x, y);
    let err = session.edit_error().unwrap_or("");
    assert!(
        err.contains("formula") && err.contains("TeX"),
        "status bar should say this click edits TeX, got {err:?}"
    );
    assert!(
        !err.contains("in place only"),
        "the old dialog sentence is not this click path: {err}"
    );
    assert_eq!(session.popover_id(), Some("root.formula"));
    assert!(
        session.body_caret().is_none(),
        "a formula click does not place a body caret"
    );
    assert!(session.edit_escape());
    assert!(session.popover_id().is_none());

    session.jump_to_page(0);
    let (w, h) = session.scaled_size();
    let (x, y) = session.page_view(w, h).pt_to_window(1.0, 1.0);
    click(&mut session, x, y);
    let err = session.edit_error().unwrap_or("");
    assert!(
        err.contains("no text"),
        "a margin click should name the empty region, got {err:?}"
    );
    assert!(
        !err.contains("in place only"),
        "the old dialog must not replace the click reason: {err}"
    );
    assert!(session.popover_id().is_none());
}

#[test]
fn math_source_click() {
    use k2f_core::{NodeContent, SemanticNode};

    let mut ed = Editor::open_dir(&common::repo_root().join("templates/blank")).unwrap();
    let formula = SemanticNode {
        id: "root.formula".into(),
        role: "math".into(),
        content: NodeContent::Math("x".into()),
        ..Default::default()
    };
    ed.insert_node("root", 0, &serde_json::to_string(&formula).unwrap())
        .unwrap();
    let bytes = ed.save_bytes().unwrap();
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.toggle_edit();

    let (x, y) = session
        .box_click_point("root.formula")
        .expect("formula box");
    click(&mut session, x, y);
    assert_eq!(session.popover_id(), Some("root.formula"));
    assert!(session.body_caret().is_none());
    let err = session.edit_error().unwrap_or("");
    assert!(
        err.contains("TeX") && err.contains("formula"),
        "status bar should say this click edits TeX, got {err:?}"
    );

    session.type_text(r"\notacommand");
    let (x, y) = session.popover_save_point().expect("apply tex");
    click(&mut session, x, y);
    assert_eq!(session.body_text("root.formula").as_deref(), Some("x"));
    assert!(session.body_caret().is_none());
    assert_eq!(session.popover_id(), Some("root.formula"));
    let err = session.edit_error().unwrap_or("");
    assert!(
        err.contains("MATH"),
        "a rejected source should show the layout reason, got {err:?}"
    );

    assert!(session.edit_escape());
    let (x, y) = session
        .box_click_point("root.formula")
        .expect("formula box");
    click(&mut session, x, y);
    session.type_text("y");
    let (x, y) = session.popover_save_point().expect("apply tex");
    click(&mut session, x, y);
    assert_eq!(session.body_text("root.formula").as_deref(), Some("xy"));
    assert!(session.body_caret().is_none());
    assert!(session.popover_id().is_none());
    assert!(session.edit_error().is_none(), "{:?}", session.edit_error());
}

fn place_on_total(session: &mut Session, right: bool) {
    let (x, y) = session
        .glyph_click_point("invoice.total", 0, right)
        .expect("invoice.total glyph");
    click(session, x, y);
}

#[test]
fn glyph_halves_and_keycap_grapheme_are_not_split() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    place_on_total(&mut session, false);
    assert_eq!(session.body_caret(), Some(("invoice.total".into(), 0)));
    place_on_total(&mut session, true);
    assert_eq!(
        session.body_caret().map(|(_, index)| index),
        Some(1),
        "right half of a single scalar"
    );

    place_on_total(&mut session, false);
    session.type_text("1️⃣");
    let end = session.body_caret().expect("after keycap").1;
    assert!(end > 1, "keycap caret {end}");
    let (x, y) = session
        .glyph_click_point("invoice.total", 0, true)
        .expect("keycap right half");
    click(&mut session, x, y);
    assert_eq!(session.body_caret().unwrap().1, end);
    let (x, y) = session
        .glyph_click_point("invoice.total", 0, false)
        .unwrap();
    click(&mut session, x, y);
    assert_eq!(session.body_caret().unwrap().1, 0);
}

#[test]
fn type_ime_and_backspace_match_compile() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    place_on_total(&mut session, false);
    session.type_text("Q");
    assert!(session.body_matches_compile().unwrap());
    session.commit_ime("文");
    let text = session.body_text("invoice.total").unwrap();
    assert!(text.contains('Q') && text.contains('文'), "{text}");
    assert!(session.body_matches_compile().unwrap());
    session.backspace_key();
    let text = session.body_text("invoice.total").unwrap();
    assert!(text.contains('Q'), "{text}");
    assert!(!text.contains('文'), "{text}");
    assert!(session.body_matches_compile().unwrap());
}

#[test]
fn preedit_leaves_package_text_until_commit() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    place_on_total(&mut session, false);
    let before = session.body_text("invoice.total").unwrap();
    session.set_preedit("拼");
    assert_eq!(session.body_text("invoice.total").unwrap(), before);
    session.commit_ime("文");
    assert_ne!(session.body_text("invoice.total").unwrap(), before);
    assert!(session.body_text("invoice.total").unwrap().contains('文'));
}

#[test]
fn moving_the_caret_does_not_relayout() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    let before = session.relayout_count();
    place_on_total(&mut session, false);
    session.move_body(false, false);
    session.move_body(true, true);
    session.move_body_edge(true, false);
    session.move_body_edge(false, true);
    assert_eq!(session.relayout_count(), before);
}

#[test]
fn save_keeps_disk_bytes_until_compile() {
    let bytes = common::published_invoice_bytes();
    let before_hash = hash_of(&bytes);
    let (mut session, path) = on_disk("inplace-save");
    let before = std::fs::read(&path).unwrap();
    session.toggle_edit();
    place_on_total(&mut session, false);
    session.type_text("Z");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    session.save_body().unwrap();
    let after = std::fs::read(&path).unwrap();
    assert_ne!(after, before);
    let reopened = AppState::open(&after).unwrap();
    let text = reopened
        .doc()
        .selection("invoice.total")
        .unwrap()
        .text
        .unwrap();
    assert!(text.starts_with('Z'), "{text}");
    assert_ne!(reopened.doc().content_hash().unwrap(), before_hash);
    let pkg = k2f_package::unpack_bytes(&after).unwrap();
    let lock: k2f_core::LockFile = serde_json::from_str(pkg.lock_json.as_ref().unwrap()).unwrap();
    let again = k2f_edit::EditSession::open(pkg).unwrap();
    assert_eq!(again.geometry(), &lock.geometry);
    assert_eq!(again.render_plan(), &lock.render_plan);
}

#[test]
fn enter_splits_the_paragraph_and_undo_restores_it() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    place_on_total(&mut session, true);
    let text = session.body_text("invoice.total").unwrap();
    let layouts = session.relayout_count();
    session.press_enter();
    assert_ne!(session.body_root_json().unwrap().len(), text.len());
    assert!(session.body_text("invoice.total").unwrap().len() < text.len());
    assert!(session.relayout_count() > layouts);
    assert!(session.body_matches_compile().unwrap());
    session.run_command(k2f_reader::ui::Command::Undo);
    assert_eq!(session.body_text("invoice.total").unwrap(), text);
    assert!(session.body_matches_compile().unwrap());
}

const CARET_INK: u32 = 0xFF1A1A1A;
const PREEDIT_INK: u32 = 0xFF1A66CC;
const SAVE_BLUE: u32 = 0x007AFF;

fn frame_of(session: &mut Session) -> (u32, Vec<u32>) {
    let (w, h) = session.scaled_size();
    session.set_window_size(w, h);
    (w, session.compose_frame(w, h))
}

fn ink(buf: &[u32], color: u32) -> usize {
    buf.iter().filter(|px| **px == color).count()
}

/// A window wider than the sheet centers the page. The caret used to be painted
/// with `scaled_size`, which is the bitmap width, so the mark landed in the left blank.
#[test]
fn caret_and_selection_include_the_left_letterbox() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    let (fit_w, fit_h) = session.scaled_size();
    let win_w = fit_w + 480;
    let win_h = fit_h;
    session.set_window_size(win_w, win_h);
    let view = session.page_view(win_w, win_h);
    assert!(
        view.origin_x > 100.0,
        "window must letterbox the page, origin_x {}",
        view.origin_x
    );

    let (x0, y0) = session
        .glyph_click_point("invoice.total", 0, false)
        .expect("invoice.total glyph");
    assert!(
        x0 >= view.origin_x,
        "click {x0} is still in the left blank; page starts at {}",
        view.origin_x
    );
    let (x1, _y1) = session
        .glyph_click_point("invoice.total", 5, true)
        .expect("later glyph");
    click(&mut session, x0, y0);
    assert_eq!(session.body_caret(), Some(("invoice.total".into(), 0)));
    let before = session.compose_frame(win_w, win_h);

    session.pointer_down(x0, y0);
    session.pointer_move(x1, y0);
    session.pointer_up(x1, y0);
    let frame = session.compose_frame(win_w, win_h);

    let caret_x = (0..win_w)
        .filter(|col| (0..win_h).any(|row| frame[(row * win_w + *col) as usize] == CARET_INK))
        .min()
        .expect("caret ink");
    assert!(
        (caret_x as f64 - x1).abs() < 40.0,
        "caret column {caret_x} is far from the click {x1}; left blank is {}",
        view.origin_x
    );
    let unshifted = x1 - view.origin_x;
    assert!(
        (caret_x as f64 - unshifted).abs() > view.origin_x * 0.5,
        "caret {caret_x} was drawn as if the page started at x=0 (near {unshifted})"
    );

    let mut sel_x = Vec::new();
    for (i, (now, was)) in frame.iter().zip(before.iter()).enumerate() {
        if now != was && *now != CARET_INK && *was != CARET_INK {
            sel_x.push((i as u32) % win_w);
        }
    }
    assert!(!sel_x.is_empty(), "dragging must paint a selection");
    let sel_min = *sel_x.iter().min().unwrap();
    let sel_max = *sel_x.iter().max().unwrap();
    assert!(
        sel_min as f64 + 2.0 >= view.origin_x,
        "selection starts at {sel_min}, inside the left blank (page at {})",
        view.origin_x
    );
    assert!(
        (sel_min as f64 - x0).abs() < 40.0 && (sel_max as f64 - x1).abs() < 48.0,
        "selection {sel_min}..{sel_max} does not cover the drag {x0}..{x1}"
    );
}

#[test]
fn grapheme_motion_backspace_and_newline_stay_inside_the_node() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    place_on_total(&mut session, false);
    let original = session.body_text("invoice.total").unwrap();
    let tree = session.body_root_json().unwrap();
    let layouts = session.relayout_count();
    session.backspace_key();
    assert_eq!(session.body_text("invoice.total").unwrap(), original);
    assert_eq!(session.body_root_json().unwrap(), tree);
    assert_eq!(
        session.relayout_count(),
        layouts,
        "char 0 does not relayout"
    );

    session.type_text("1️⃣");
    let end = session.body_caret().unwrap().1;
    assert!(end > 1, "keycap is more than one scalar, caret {end}");
    session.move_body(true, false);
    assert_eq!(
        session.body_caret().unwrap().1,
        0,
        "one arrow skips the whole keycap"
    );
    session.move_body(false, false);
    assert_eq!(session.body_caret().unwrap().1, end);
    session.move_body(true, false);
    session.delete_key();
    assert_eq!(session.body_text("invoice.total").unwrap(), original);

    session.type_text("1️⃣");
    session.backspace_key();
    assert_eq!(session.body_text("invoice.total").unwrap(), original);
    assert!(session.body_matches_compile().unwrap());

    session.move_body(false, false);
    session.move_body_edge(true, false);
    let len = session.body_text("invoice.total").unwrap().chars().count();
    assert_eq!(session.body_caret().unwrap().1, len);
    session.move_body_edge(false, false);
    assert_eq!(session.body_caret().unwrap().1, 0);

    session.type_text("\n");
    session.type_text("a\nb");
    assert_eq!(session.body_text("invoice.total").unwrap(), original);
    assert_eq!(session.body_root_json().unwrap(), tree);
}

#[test]
fn shift_drag_copies_one_node_and_stops_at_its_edge() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    place_on_total(&mut session, false);
    session.move_body(false, true);
    let copied = session.active_copy().expect("selection copy").plain;
    assert_eq!(copied, "G");
    assert_ne!(copied, session.body_text("invoice.total").unwrap());

    let (x0, y0) = session
        .glyph_click_point("invoice.total", 0, false)
        .unwrap();
    let (x1, y1) = session.glyph_click_point("invoice.total", 5, true).unwrap();
    session.pointer_down(x0, y0);
    session.pointer_move(x1, y1);
    session.pointer_up(x1, y1);
    let dragged = session.active_copy().expect("drag copy").plain;
    assert!(dragged.starts_with('G'), "{dragged}");
    assert!(dragged.len() > 1, "{dragged}");
    assert_eq!(session.body_caret().unwrap().0, "invoice.total");

    let (hx, hy) = box_center(&mut session, "invoice.header");
    session.pointer_down(x0, y0);
    session.pointer_move(hx, hy);
    session.pointer_up(hx, hy);
    assert_eq!(
        session.body_caret().map(|c| c.0),
        Some("invoice.total".into())
    );
    assert!(session.active_copy().is_none());
}

#[test]
fn caret_preedit_underline_and_save_are_window_chrome() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    let (_, bare) = frame_of(&mut session);
    place_on_total(&mut session, false);
    let (x, y, w, h) = session.ime_cursor_area().expect("caret feeds IME");
    assert!(w >= 1.0 && h >= 1.0 && x.is_finite() && y.is_finite());
    let (_, with_caret) = frame_of(&mut session);
    assert!(ink(&with_caret, CARET_INK) > ink(&bare, CARET_INK));

    let before = session.body_text("invoice.total").unwrap();
    session.set_preedit("拼");
    assert_eq!(session.body_text("invoice.total").unwrap(), before);
    assert!(session.body_matches_compile().unwrap());
    let (_, with_line) = frame_of(&mut session);
    assert!(ink(&with_line, PREEDIT_INK) > ink(&with_caret, PREEDIT_INK));

    session.commit_ime("文");
    let (width, painted) = frame_of(&mut session);
    let xs: Vec<u32> = (0..width)
        .filter(|x| session.chrome_hit(*x as f64 + 0.5, 28.0) == Some(ChromeHit::Save))
        .collect();
    assert!(!xs.is_empty(), "in-place edit shows Save");
    let blues = xs
        .iter()
        .filter(|x| painted[(28 * width + **x) as usize] == SAVE_BLUE)
        .count();
    assert!(
        blues > 8,
        "Save stays active after a body edit, blue pixels {blues}"
    );
}

#[test]
fn save_as_leaves_the_original_and_opens_the_compiled_copy() {
    let bytes = common::published_invoice_bytes();
    let before_hash = hash_of(&bytes);
    let (mut session, path) = on_disk("inplace-save-as");
    let before = std::fs::read(&path).unwrap();
    session.toggle_edit();
    place_on_total(&mut session, false);
    session.type_text("Z");
    let dest = common::scratch("inplace-save-as-copy").join("copy.K2F");
    session.save_body_as(&dest).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let after = std::fs::read(&dest).unwrap();
    assert_ne!(after, before);
    let reopened = AppState::open(&after).unwrap();
    let text = reopened
        .doc()
        .selection("invoice.total")
        .unwrap()
        .text
        .unwrap();
    assert!(text.starts_with('Z'), "{text}");
    assert_ne!(reopened.doc().content_hash().unwrap(), before_hash);
    let pkg = k2f_package::unpack_bytes(&after).unwrap();
    let lock: k2f_core::LockFile = serde_json::from_str(pkg.lock_json.as_ref().unwrap()).unwrap();
    let again = k2f_edit::EditSession::open(pkg).unwrap();
    assert_eq!(again.geometry(), &lock.geometry);
    assert_eq!(again.render_plan(), &lock.render_plan);
}

#[test]
fn form_preedit_and_save_do_not_change_page_count() {
    let bytes = Editor::open_dir(&common::repo_root().join("examples/form_application"))
        .unwrap()
        .save_bytes()
        .unwrap();
    let pages = AppState::open(&bytes).unwrap().page_count();
    let path = common::write_k2f(&common::scratch("form-pages"), &bytes);
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.set_source_path(Some(path.clone()));
    session.toggle_edit();
    let layouts = session.relayout_count();
    let stats = session.measure_stats();
    assert!(session.fill_click_id("app.name"));
    session.set_preedit("拼");
    assert_eq!(session.relayout_count(), layouts);
    assert_eq!(session.measure_stats(), stats);
    assert_eq!(session.app().unwrap().page_count(), pages);
    session.commit_ime("Alice");
    assert_eq!(session.relayout_count(), layouts);
    assert_eq!(session.measure_stats(), stats);
    let name = session
        .app()
        .unwrap()
        .form_fields()
        .into_iter()
        .find(|field| field.id == "app.name")
        .unwrap();
    assert!(
        name.value.is_empty(),
        "form preedit stays out of the package"
    );
    session.save_fill().unwrap();
    let again = AppState::open(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(again.page_count(), pages);
    let saved = again
        .form_fields()
        .into_iter()
        .find(|field| field.id == "app.name")
        .unwrap();
    assert_eq!(saved.value, "Alice");
}

#[test]
fn a_new_page_from_typing_is_reachable_before_save() {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    let lock_pages = session.app().unwrap().page_count();
    place_on_total(&mut session, false);
    session.move_body_edge(true, false);
    session.type_text(&"Grand Total: $7,047.00 ".repeat(80));
    assert!(session.body_matches_compile().unwrap());
    let shown = session.body_page_count().unwrap();
    assert!(shown > lock_pages, "shown {shown}, lock {lock_pages}");
    assert_eq!(session.app().unwrap().page_count(), lock_pages);
    session.jump_to_page(0);
    let mut moves = 0;
    loop {
        let y = session.scroll_y();
        session.apply(Action::NextPage);
        if (session.scroll_y() - y).abs() < 0.5 {
            break;
        }
        moves += 1;
        assert!(moves < 40, "page walk did not stop");
    }
    assert_eq!(moves + 1, shown);
}

#[test]
fn size_drag_commits_once() {
    use k2f_core::{NodeContent, Pt, SemanticNode};

    let mut ed = Editor::open_dir(&common::repo_root().join("templates/blank")).unwrap();
    let picture = SemanticNode {
        id: "root.fig".into(),
        role: "body".into(),
        content: NodeContent::Image {
            src: "assets/images/logo.png".into(),
            width: Pt(80_000),
            height: Pt(40_000),
        },
        ..Default::default()
    };
    ed.insert_node("root", 0, &serde_json::to_string(&picture).unwrap())
        .unwrap();
    let bytes = ed.save_bytes().unwrap();
    let logo =
        std::fs::read(common::repo_root().join("examples/invoice/assets/images/logo.png")).unwrap();
    let mut pkg = k2f_package::unpack_bytes(&bytes).unwrap();
    pkg.assets.insert("assets/images/logo.png".into(), logo);
    let bytes = k2f_package::pack_bytes(&pkg).unwrap();
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.toggle_edit();
    let start = image_width(&session);
    assert_eq!(start, 80_000);

    let (x, y) = session.box_edge_point("root.fig").expect("image edge");
    session.pointer_down(x, y);
    session.pointer_move(x + 24.0, y);
    session.pointer_move(x + 70.0, y);
    assert_eq!(
        image_width(&session),
        start,
        "a move only previews; State A stays put"
    );
    session.pointer_up(x + 70.0, y);
    let widened = image_width(&session);
    assert!(
        widened > start,
        "release writes the declared width, got {widened}"
    );
    assert!(session.edit_error().is_none(), "{:?}", session.edit_error());

    session.run_command(k2f_reader::ui::Command::Undo);
    assert_eq!(image_width(&session), start);

    let (x, y) = session.box_edge_point("root.fig").expect("image edge");
    session.pointer_down(x, y);
    session.pointer_move(x - 4000.0, y);
    session.pointer_up(x - 4000.0, y);
    assert_eq!(
        image_width(&session),
        start,
        "a non-positive size is refused"
    );
    let err = session.edit_error().unwrap_or("");
    assert!(
        err.contains("positive"),
        "the status bar must say why the drag was refused, got {err:?}"
    );

    session.run_command(k2f_reader::ui::Command::Undo);
    let err = session.edit_error().unwrap_or("");
    assert!(
        err.contains("empty"),
        "the refused drag must not record a step, got {err:?}"
    );
}

fn image_width(session: &Session) -> i64 {
    let value: serde_json::Value =
        serde_json::from_str(&session.body_root_json().unwrap()).unwrap();
    fn find(value: &serde_json::Value) -> Option<i64> {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("type").and_then(|kind| kind.as_str()) == Some("image") {
                    return map
                        .get("value")
                        .and_then(|body| body.get("width"))
                        .and_then(|width| width.as_i64());
                }
                map.values().find_map(find)
            }
            serde_json::Value::Array(items) => items.iter().find_map(find),
            _ => None,
        }
    }
    find(&value).expect("image width")
}
