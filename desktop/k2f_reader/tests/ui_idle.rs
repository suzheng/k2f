//! One quiet second in edit mode compares session geometry with `compile_outcome`.
//! A pre-edit is not quiet, and the second starts again when it ends.

mod common;

use std::thread;
use std::time::Duration;

use k2f_reader::ui::Session;
use k2f_reader::AppState;

fn click(session: &mut Session, x: f64, y: f64) {
    session.pointer_down(x, y);
    session.pointer_up(x, y);
}

fn place_on_total(session: &mut Session) {
    let (x, y) = session
        .glyph_click_point("invoice.total", 0, false)
        .expect("invoice.total glyph");
    click(session, x, y);
}

fn quiet() {
    thread::sleep(Duration::from_millis(1100));
}

#[test]
fn quiet_second_repairs_one_unit_and_leaves_state_a() {
    let bytes = common::published_invoice_bytes();
    let path = common::write_k2f(&common::scratch("idle-repair"), &bytes);
    let on_disk = std::fs::read(&path).unwrap();
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.set_source_path(Some(path.clone()));
    session.toggle_edit();
    place_on_total(&mut session);
    let root = session.body_root_json();
    let caret = session.body_caret();
    let text = session.body_text("invoice.total");
    let layouts = session.relayout_count();

    session.corrupt_cached_unit();
    assert!(!session.body_matches_compile().unwrap());
    assert!(!session.tick_geometry_check());
    assert!(session.edit_error().is_none());

    quiet();
    assert!(session.tick_geometry_check());
    let fault = session.edit_error().expect("engine error");
    assert!(fault.contains("ENGINE_ERROR"), "{fault}");
    assert!(session.body_matches_compile().unwrap());
    assert_eq!(session.body_root_json(), root);
    assert_eq!(session.body_caret(), caret);
    assert_eq!(session.body_text("invoice.total"), text);
    assert_eq!(session.relayout_count(), layouts);
    assert_eq!(std::fs::read(&path).unwrap(), on_disk);
}

#[test]
fn preedit_restarts_the_quiet_second() {
    let bytes = common::published_invoice_bytes();
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.toggle_edit();
    place_on_total(&mut session);
    let text = session.body_text("invoice.total").unwrap();
    session.corrupt_cached_unit();
    assert!(!session.tick_geometry_check(), "arm the quiet second");

    session.set_preedit("x");
    assert_eq!(session.body_text("invoice.total").unwrap(), text);
    quiet();
    assert!(
        !session.tick_geometry_check(),
        "a pre-edit must not run the idle compile"
    );
    assert!(session.edit_error().is_none());
    assert!(!session.body_matches_compile().unwrap());

    session.set_preedit("");
    assert!(
        !session.tick_geometry_check(),
        "ending a pre-edit starts a new quiet second"
    );
    assert!(session.edit_error().is_none());

    quiet();
    assert!(session.tick_geometry_check());
    assert!(session.edit_error().unwrap().contains("ENGINE_ERROR"));
    assert!(session.body_matches_compile().unwrap());
    assert_eq!(session.body_text("invoice.total").unwrap(), text);
}
