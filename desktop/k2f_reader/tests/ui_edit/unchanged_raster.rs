//! Unchanged letter pages keep the previous baseline.

#[path = "letter_pages.rs"]
mod letter_pages;

use k2f_reader::ui::Session;
use k2f_reader::AppState;
use letter_pages::FIRST_PARA;

#[test]
fn unchanged_page_keeps_raster() {
    let bytes = letter_pages::packed_letter(10, 9, 11, false);
    let mut session = open_editing(&bytes);
    let pages = session.body_page_count().expect("pages");
    assert!(
        (9..=11).contains(&pages),
        "letter sample is {pages} pages, want about 10"
    );
    click_glyph(&mut session, FIRST_PARA, true);
    let (node, index) = session.body_caret().expect("caret");
    assert_eq!(node, FIRST_PARA);
    assert!(index > 0, "backspace would merge paragraphs");
    let caret = session.app().expect("app").page();
    assert_ne!(caret, pages - 1, "the caret is already on the last page");

    let other = baseline(&session, pages - 1);
    let edited = baseline(&session, caret);
    session.paint_display_marker(caret);
    session.paint_display_marker(pages - 1);

    session.backspace_key();
    assert!(
        session.edit_error().is_none(),
        "{}",
        session.edit_error().unwrap_or("")
    );
    assert_eq!(session.body_page_count(), Some(pages));
    assert!(
        session.body_matches_compile().expect("compile"),
        "delete diverged from compile_outcome"
    );
    assert_eq!(
        session.last_body_rasters(),
        &[caret],
        "rastered {:?}, caret page {caret}",
        session.last_body_rasters()
    );
    assert_eq!(baseline(&session, pages - 1), other);
    assert_ne!(baseline(&session, caret), edited);
    assert!(
        session.body_text(FIRST_PARA).unwrap().starts_with("ear"),
        "{}",
        session.body_text(FIRST_PARA).unwrap()
    );
    assert!(!session.has_page_display(caret));
    assert!(session.has_page_display(pages - 1));
}

#[test]
fn unchanged_page_keeps_raster_with_header() {
    let bytes = letter_pages::packed_letter(2, 2, 3, true);
    let mut session = open_editing(&bytes);
    let pages = session.body_page_count().expect("pages");
    assert!(
        (2..=3).contains(&pages),
        "header sample is {pages} pages, want 2 or 3"
    );
    click_glyph(&mut session, FIRST_PARA, false);
    let caret = session.app().expect("app").page();
    assert_ne!(caret, pages - 1);
    let last = baseline(&session, pages - 1);
    session.paint_display_marker(pages - 1);

    session.type_text("X");
    assert!(
        session.edit_error().is_none(),
        "{}",
        session.edit_error().unwrap_or("")
    );
    assert_eq!(
        session.body_page_count(),
        Some(pages),
        "the page count changed"
    );
    assert!(
        session.body_matches_compile().expect("compile"),
        "header edit diverged from compile_outcome"
    );
    assert!(
        !session.last_body_rasters().contains(&(pages - 1)),
        "last page was rastered: {:?}",
        session.last_body_rasters()
    );
    assert_eq!(
        session.last_body_rasters(),
        &[caret],
        "rastered {:?}, caret page {caret}",
        session.last_body_rasters()
    );
    assert_eq!(baseline(&session, pages - 1), last);
    assert!(session.has_page_display(pages - 1));
    assert!(session.body_text(FIRST_PARA).unwrap().starts_with('X'));
}

fn open_editing(bytes: &[u8]) -> Session {
    let mut session = Session::new(AppState::open(bytes).unwrap()).unwrap();
    session.toggle_edit();
    assert!(session.is_editing(), "edit mode did not open");
    assert!(
        session.edit_error().is_none(),
        "{}",
        session.edit_error().unwrap_or("")
    );
    session
}

fn click_glyph(session: &mut Session, id: &str, right: bool) {
    let (x, y) = session
        .glyph_click_point(id, 0, right)
        .unwrap_or_else(|| panic!("{id} glyph"));
    session.pointer_down(x, y);
    session.pointer_up(x, y);
}

fn baseline(session: &Session, page: usize) -> (u32, u32, Vec<u32>) {
    let (width, height, pixels) = session
        .page_baseline(page)
        .unwrap_or_else(|| panic!("page {page}"));
    assert!(
        width > 100 && height > 100,
        "page {page} is {width}x{height}"
    );
    assert_eq!(
        (width, height),
        (1190, 1684),
        "page {page} is not a letter sheet"
    );
    (width, height, pixels.to_vec())
}
