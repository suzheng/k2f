//! Keystroke stages on letter pages. Milliseconds are printed, not asserted.
//!
//! cargo test -p k2f_reader --test keystroke_time page_unchanged_after_letter
//! cargo test -p k2f_reader --release --test keystroke_time -- --ignored --nocapture --test-threads=1

#[path = "keystroke_time/paint.rs"]
mod paint;
#[path = "keystroke_time/sample.rs"]
mod sample;

use std::time::{Duration, Instant};

use k2f_core::{GeometryNode, LayoutResult, Page, PageRenderPlan, RenderPlan};
use k2f_edit::{BytePos, EditSession};
use paint::PaintReport;
use sample::FIRST_PARA;

#[test]
fn page_unchanged_after_letter() {
    let mut session = sample::open_header_sample();
    assert!(
        session.matches_compile().expect("compile"),
        "open diverged from compile_outcome"
    );
    let before_geo = session.geometry().clone();
    let before_plan = session.render_plan().clone();
    let pages = before_geo.pages.len();
    assert!(
        (2..=3).contains(&pages),
        "header sample is {pages} pages, want 2 or 3"
    );
    assert_headers(&before_geo);
    let height = node_height(&before_geo, FIRST_PARA);
    let caret_before = pages_with(&before_geo, FIRST_PARA);
    assert_eq!(caret_before.len(), 1, "paragraph split: {caret_before:?}");

    let misses = session.measure_stats().1;
    session
        .insert_bytes(FIRST_PARA, BytePos(0), "X")
        .expect("insert");
    let (prepare_validate, prepare_relayout) = session.prepare_times();
    assert!(prepare_validate > Duration::ZERO);
    assert!(prepare_relayout > Duration::ZERO);
    assert!(session.layout_time() > Duration::ZERO);
    let miss_delta = session.measure_stats().1 - misses;
    assert_eq!(
        session.pagination_recomputed(),
        1,
        "top-level items relaid out; measure misses +{miss_delta}"
    );
    assert!(
        miss_delta < 8,
        "measure misses grew with the page count: +{miss_delta}"
    );
    assert_eq!(session.geometry().pages.len(), pages);
    assert_eq!(
        node_height(session.geometry(), FIRST_PARA),
        height,
        "the extra letter wrapped"
    );
    assert!(session.node_text(FIRST_PARA).unwrap().starts_with('X'));
    assert!(
        session.matches_compile().expect("compile"),
        "edit diverged from compile_outcome"
    );

    let caret = pages_with(session.geometry(), FIRST_PARA);
    assert_eq!(caret, caret_before);
    let mut compared = 0;
    for page in &before_geo.pages {
        if caret.contains(&page.index) {
            let after = page_at(session.geometry(), page.index);
            assert_ne!(page, after, "caret page {} did not change", page.index);
            continue;
        }
        assert_same_page(page, page_at(session.geometry(), page.index));
        assert_same_plan(
            plan_at(&before_plan, page.index),
            plan_at(session.render_plan(), page.index),
        );
        compared += 1;
    }
    assert!(compared >= 1, "no page was compared");
}

#[test]
#[ignore = "local keystroke stage timings; not a CI threshold"]
fn print_keystroke_stages() {
    let mut session = sample::open_about_90();
    let pages = session.geometry().pages.len();
    session
        .insert_bytes(FIRST_PARA, BytePos(0), "X")
        .expect("warmup insert");
    session
        .delete_bytes(FIRST_PARA, BytePos(0), BytePos(1))
        .expect("warmup delete");

    let height = node_height(session.geometry(), FIRST_PARA);
    let insert = time_edit(&mut session, true);
    assert_eq!(
        node_height(session.geometry(), FIRST_PARA),
        height,
        "insert wrapped; {}",
        edit_line("insert", &insert)
    );
    let delete = time_edit(&mut session, false);
    print_edit("insert", &insert);
    print_edit("delete", &delete);
    let _ = std::io::Write::flush(&mut std::io::stdout());
    assert_edit("insert", &insert, pages);
    assert_edit("delete", &delete, pages);

    let fonts = session.fonts().clone();
    let images = session.package().assets.clone();
    let shown = session.shown_layout();
    let paint = paint::time_pages(&shown.geometry, &shown.render_plan, &fonts, &images);
    let per_page_raster = paint.raster.as_secs_f64() * 1000.0 / paint.pages as f64;
    let delete_total = delete.wall + paint.load_sum + paint.raster + paint.encode + paint.decode;

    println!("pages={pages} px={}x{}", paint.width, paint.height);
    print_paint(&paint, per_page_raster, delete_total);
    let _ = std::io::Write::flush(&mut std::io::stdout());
    assert_eq!(session.geometry().pages.len(), pages);
    assert!(
        session.matches_compile().expect("compile"),
        "90-page letter diverged from compile_outcome"
    );
}

struct EditTimes {
    wall: Duration,
    prepare_validate: Duration,
    prepare_relayout: Duration,
    layout: Duration,
    placed: usize,
    miss_delta: u64,
    relayouts: u64,
}

fn time_edit(session: &mut EditSession, insert: bool) -> EditTimes {
    let misses = session.measure_stats().1;
    let relayouts = session.relayout_count();
    let started = Instant::now();
    if insert {
        session
            .insert_bytes(FIRST_PARA, BytePos(0), "X")
            .expect("insert");
    } else {
        session
            .delete_bytes(FIRST_PARA, BytePos(0), BytePos(1))
            .expect("delete");
    }
    let wall = started.elapsed();
    let (prepare_validate, prepare_relayout) = session.prepare_times();
    EditTimes {
        wall,
        prepare_validate,
        prepare_relayout,
        layout: session.layout_time(),
        placed: session.pagination_recomputed(),
        miss_delta: session.measure_stats().1 - misses,
        relayouts: session.relayout_count() - relayouts,
    }
}

fn print_edit(name: &str, edit: &EditTimes) {
    println!("{}", edit_line(name, edit));
}

fn edit_line(name: &str, edit: &EditTimes) -> String {
    format!(
        "{name} wall_ms={} prepare_validate_ms={} prepare_relayout_ms={} layout_ms={} placed={} miss_delta={} relayouts={}",
        ms(edit.wall),
        ms(edit.prepare_validate),
        ms(edit.prepare_relayout),
        ms(edit.layout),
        edit.placed,
        edit.miss_delta,
        edit.relayouts,
    )
}

fn assert_edit(name: &str, edit: &EditTimes, pages: usize) {
    assert_eq!(
        edit.placed,
        1,
        "{name} relaid out more than the edited item; {}",
        edit_line(name, edit)
    );
    assert_eq!(
        edit.relayouts,
        1,
        "{name} relayout_count; {}",
        edit_line(name, edit)
    );
    assert!(
        edit.miss_delta < 8 && edit.miss_delta.saturating_mul(10) < pages as u64,
        "{name} measure misses scaled with {pages} pages; {}",
        edit_line(name, edit)
    );
}

fn print_paint(paint: &PaintReport, per_page_raster: f64, delete_total: Duration) {
    println!(
        "load_faces_once_ms={} load_faces_second_ms={} load_faces_sum_ms={} raster_ms={} raster_per_page_ms={per_page_raster:.3} encode_png_ms={} decode_png_ms={} delete_plus_paint_ms={}",
        ms(paint.load_first),
        ms(paint.load_second),
        ms(paint.load_sum),
        ms(paint.raster),
        ms(paint.encode),
        ms(paint.decode),
        ms(delete_total),
    );
}

fn ms(d: Duration) -> String {
    format!("{:.3}", d.as_secs_f64() * 1000.0)
}

fn assert_headers(geometry: &LayoutResult) {
    for page in &geometry.pages {
        assert!(
            contains(&page.root, "hdr"),
            "page {} has no running header",
            page.index
        );
    }
}

fn assert_same_page(before: &Page, after: &Page) {
    if before == after {
        return;
    }
    panic!(
        "page {} changed at {}",
        before.index,
        json_path(before, after)
    );
}

fn assert_same_plan(before: &PageRenderPlan, after: &PageRenderPlan) {
    if before == after {
        return;
    }
    panic!(
        "render plan {} changed at {}",
        before.index,
        json_path(before, after)
    );
}

fn json_path<T: serde::Serialize>(before: &T, after: &T) -> String {
    let left = serde_json::to_value(before).expect("serialize");
    let right = serde_json::to_value(after).expect("serialize");
    first_diff("$", &left, &right).unwrap_or_else(|| "value".into())
}

fn first_diff(path: &str, left: &serde_json::Value, right: &serde_json::Value) -> Option<String> {
    use serde_json::Value;
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            for (key, av) in a {
                match b.get(key) {
                    None => return Some(format!("{path}.{key} missing after")),
                    Some(bv) if av != bv => {
                        return first_diff(&format!("{path}.{key}"), av, bv)
                            .or_else(|| Some(format!("{path}.{key}")));
                    }
                    _ => {}
                }
            }
            for key in b.keys() {
                if !a.contains_key(key) {
                    return Some(format!("{path}.{key} extra after"));
                }
            }
            None
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{path}.len {} vs {}", a.len(), b.len()));
            }
            for (i, (av, bv)) in a.iter().zip(b).enumerate() {
                if av != bv {
                    return first_diff(&format!("{path}[{i}]"), av, bv)
                        .or_else(|| Some(format!("{path}[{i}]")));
                }
            }
            None
        }
        _ if left != right => Some(format!("{path}: {} != {}", clip(left), clip(right))),
        _ => None,
    }
}

fn clip(value: &serde_json::Value) -> String {
    let text = value.to_string();
    if text.len() <= 80 {
        return text;
    }
    let mut end = 80;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

fn page_at(geometry: &LayoutResult, index: usize) -> &Page {
    geometry
        .pages
        .iter()
        .find(|page| page.index == index)
        .unwrap_or_else(|| panic!("missing page {index}"))
}

fn plan_at(plan: &RenderPlan, index: usize) -> &PageRenderPlan {
    plan.pages
        .iter()
        .find(|page| page.index == index)
        .unwrap_or_else(|| panic!("missing render plan {index}"))
}

fn pages_with(geometry: &LayoutResult, id: &str) -> Vec<usize> {
    geometry
        .pages
        .iter()
        .filter(|page| contains(&page.root, id))
        .map(|page| page.index)
        .collect()
}

fn node_height(geometry: &LayoutResult, id: &str) -> i128 {
    for page in &geometry.pages {
        if let Some(height) = height_of(&page.root, id) {
            return height;
        }
    }
    panic!("missing node {id}");
}

fn height_of(node: &GeometryNode, id: &str) -> Option<i128> {
    if node.id == id {
        return Some(node.height.0);
    }
    node.children.iter().find_map(|child| height_of(child, id))
}

fn contains(node: &GeometryNode, id: &str) -> bool {
    node.id == id || node.children.iter().any(|child| contains(child, id))
}
