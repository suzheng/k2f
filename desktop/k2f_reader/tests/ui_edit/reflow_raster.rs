//! A line-break delete paints the caret page before the key returns.
//! Later dirty pages stay unpainted until they scroll in.

#[path = "letter_pages.rs"]
mod letter_pages;

use std::fs;

use k2f_reader::ui::Session;
use k2f_reader::AppState;
use letter_pages::FIRST_PARA;

#[test]
fn caret_page_paints_before_reflow() {
    let bytes = letter_pages::packed_letter(6, 5, 8, false);
    let path = super::common::write_k2f(&super::common::scratch("reflow-raster"), &bytes);
    let lock_before = fs::read(&path).expect("lock file");
    let mut session = open_editing(&bytes);
    session.set_source_path(Some(path.clone()));

    let text = session.body_text(FIRST_PARA).expect("first paragraph");
    let cluster = cluster_after_break(&text);
    click_glyph(&mut session, FIRST_PARA, cluster);
    let pages = session.body_page_count().expect("pages");
    assert!(
        pages >= 4,
        "letter sample is {pages} pages, want at least 4 so one dirty page stays off screen"
    );
    let (width, height, _) = baseline(&session, 0);
    assert_eq!((width, height), (1190, 1684));

    let caret_at = session.body_caret_page().expect("caret page");
    session.jump_to_page(pages - 1);
    assert_ne!(
        caret_at,
        session.app().expect("app").page(),
        "the caret is already on the scrolled page"
    );
    let layouts = session.relayout_count();
    let before: Vec<Vec<u32>> = (0..pages).map(|i| baseline(&session, i).2).collect();

    session.backspace_key();
    assert!(
        session.edit_error().is_none(),
        "{}",
        session.edit_error().unwrap_or("")
    );
    assert_eq!(
        fs::read(&path).expect("lock after key"),
        lock_before,
        "the key wrote the package"
    );
    assert!(session.body_dirty(), "the tree was not dirty");
    assert!(
        session.relayout_count() > layouts,
        "the key did not relayout"
    );

    let window = session.body_window_pages();
    let caret = session.body_caret_page().expect("caret page");
    let painted = session.last_body_rasters().to_vec();
    let deferred = session.body_deferred_pages().to_vec();
    assert!(
        !window.is_empty(),
        "window is empty after scrolling to the last page"
    );
    assert!(
        !window.contains(&caret),
        "window is {window:?}; caret page {caret} is inside it"
    );
    assert!(
        painted.contains(&caret),
        "caret page {caret} was not rastered; window is {window:?}; rastered {painted:?}"
    );
    assert!(
        painted
            .iter()
            .all(|page| *page == caret || window.contains(page)),
        "rastered {painted:?} before the key returned; window is {window:?}; caret page {caret}"
    );
    assert!(
        !deferred.is_empty(),
        "no off-screen page was left dirty; window is {window:?}; rastered {painted:?}"
    );
    for page in &deferred {
        assert!(
            !window.contains(page) && *page != caret,
            "deferred page {page} is on screen; window is {window:?}; caret page {caret}"
        );
        assert!(
            session.page_baseline(*page).is_none(),
            "deferred page {page} still has a bitmap"
        );
    }
    for page in window.iter().chain(std::iter::once(&caret)) {
        let got = baseline(&session, *page);
        let expect = session
            .body_page_raster(*page)
            .unwrap_or_else(|| panic!("page {page} raster"));
        assert_eq!(
            (got.0, got.1),
            (expect.0, expect.1),
            "page {page} size; window is {window:?}"
        );
        assert!(
            got.2 == expect.2,
            "page {page} pixels are not the current layout; window is {window:?}"
        );
    }

    let next = deferred[0];
    let expect = session
        .body_page_raster(next)
        .unwrap_or_else(|| panic!("deferred page {next}"));
    if let Some(prior) = before.get(next) {
        assert!(
            expect.2.as_slice() != prior.as_slice(),
            "off-screen page {next} still matches the bitmap from before the line join; window is {window:?}"
        );
    }
    session.jump_to_page(next);
    let got = baseline(&session, next);
    assert_eq!((got.0, got.1), (expect.0, expect.1));
    assert!(
        got.2 == expect.2,
        "scrolled page {next} does not match a full paint of that page"
    );
    assert!(
        session.body_matches_compile().expect("compile"),
        "reflow diverged from compile_outcome"
    );
    let after = session.body_text(FIRST_PARA).unwrap();
    assert_ne!(after, text, "backspace did not change the paragraph");
    assert!(
        after.chars().filter(|c| *c == '\n').count() < text.chars().filter(|c| *c == '\n').count(),
        "backspace did not remove a newline: {after:?}"
    );
}

fn cluster_after_break(text: &str) -> usize {
    let break_at = text
        .chars()
        .position(|c| c == '\n')
        .expect("paragraph has a newline");
    text.chars()
        .enumerate()
        .find(|(index, ch)| *index > break_at && *ch != '\n')
        .map(|(index, _)| index)
        .expect("glyph after the newline")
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

fn click_glyph(session: &mut Session, id: &str, cluster: usize) {
    let (x, y) = session
        .glyph_click_point(id, cluster, false)
        .unwrap_or_else(|| panic!("{id} cluster {cluster}"));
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
    (width, height, pixels.to_vec())
}
