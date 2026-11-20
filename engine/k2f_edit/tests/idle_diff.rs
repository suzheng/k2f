//! Idle geometry must match `compile_outcome`. A one-unit cache miss is an engine error.

mod common;

use common::{compile_like, letter_package, nfd_asset_package};
use k2f_core::CharPos;
use k2f_edit::{BytePos, Caret, EditSession};

fn caret_at(id: &str, index: usize) -> Caret {
    Caret {
        node_id: id.into(),
        char_index: CharPos(index),
    }
}

#[test]
fn idle_match_keeps_geometry_and_leaves_the_lock_alone() {
    let mut session = EditSession::open(letter_package()).unwrap();
    session.place_caret(caret_at("p1", 1), false);
    let geometry = session.geometry().clone();
    let plan = session.render_plan().clone();
    let lock = session.package().lock_json.clone();
    let root = session.package().root.clone();
    let entries = session.text_measure_entries();
    let flow = session.has_flow_checkpoint();
    assert!(entries > 0, "open layout should fill the measure cache");
    assert!(flow, "open layout should keep a pagination checkpoint");

    assert!(session.reconcile_idle().unwrap());
    assert!(session.engine_fault().is_none());
    assert_eq!(session.geometry(), &geometry);
    assert_eq!(session.render_plan(), &plan);
    assert_eq!(session.text_measure_entries(), entries);
    assert_eq!(session.has_flow_checkpoint(), flow);
    assert_eq!(session.package().lock_json, lock);
    assert_eq!(session.package().root, root);
    assert_eq!(session.caret(), Some(&caret_at("p1", 1)));

    let compiled = compile_like(&session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
    let json = serde_json::to_string(&compiled.lock).unwrap();
    assert!(!json.contains("caret"));
    assert!(!json.contains("text_cache"));
    assert!(!json.contains("LayoutMemory"));
}

#[test]
fn idle_one_unit_drift_falls_back_to_compile_outcome() {
    let mut session = EditSession::open(letter_package()).unwrap();
    session.place_caret(caret_at("p1", 0), false);
    session.insert_bytes("p1", BytePos(0), "Q").unwrap();
    let root = session.package().root.clone();
    let lock = session.package().lock_json.clone();
    let caret = session.caret().cloned();
    let before = session.geometry().pages[0].root.x.0;

    session.corrupt_cached_unit();
    assert_eq!(session.geometry().pages[0].root.x.0, before + 1);
    let compiled = compile_like(&session);
    assert_ne!(session.geometry(), &compiled.lock.geometry);

    assert!(!session.reconcile_idle().unwrap());
    let fault = session.engine_fault().expect("engine error");
    assert!(fault.contains("ENGINE_ERROR"), "{fault}");
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
    assert_eq!(session.package().root, root);
    assert_eq!(session.package().lock_json, lock);
    assert_eq!(session.caret(), caret.as_ref());
    assert_eq!(session.text_measure_entries(), 0);
    assert!(!session.has_flow_checkpoint());

    session.insert_bytes("p1", BytePos(0), "Z").unwrap();
    let compiled = compile_like(&session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
    assert!(session.text_measure_entries() > 0);
    assert!(session.has_flow_checkpoint());
    assert_eq!(session.package().lock_json, lock);
    assert!(session.engine_fault().unwrap().contains("ENGINE_ERROR"));

    assert!(session.reconcile_idle().unwrap());
    assert!(session.engine_fault().unwrap().contains("ENGINE_ERROR"));
    assert_eq!(session.geometry(), &compiled.lock.geometry);
}

#[test]
fn idle_plan_unit_drift_falls_back_and_keeps_state_a() {
    let mut session = EditSession::open(letter_package()).unwrap();
    let root = session.package().root.clone();
    let lock = session.package().lock_json.clone();
    let geometry = session.geometry().clone();

    session.corrupt_cached_plan_unit();
    assert_eq!(session.geometry(), &geometry);
    let compiled = compile_like(&session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_ne!(session.render_plan(), &compiled.lock.render_plan);

    assert!(!session.reconcile_idle().unwrap());
    assert!(session.engine_fault().unwrap().contains("ENGINE_ERROR"));
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
    assert_eq!(session.package().root, root);
    assert_eq!(session.package().lock_json, lock);
    assert_eq!(session.text_measure_entries(), 0);
    assert!(!session.has_flow_checkpoint());
}

#[test]
fn idle_asset_table_matches_compile_outcome() {
    let mut session = EditSession::open(nfd_asset_package()).unwrap();
    assert!(session.text_measure_entries() > 0);
    assert!(session.reconcile_idle().unwrap());
    assert!(session.engine_fault().is_none());
    let compiled = compile_like(&session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
}
