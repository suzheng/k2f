//! Local compile-stage timings. Ignored in CI; milliseconds are not assertions.
//! Run single-threaded so another test does not share the process:
//! cargo test -p k2f_paint --release --test compile_stage_time -- --ignored --nocapture --test-threads=1

mod common;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::time::{Duration, Instant};

use k2f_core::Manifest;
use k2f_layout::{compile_outcome, compile_outcome_timed, CompileStageTimes, TimedCompile};
use k2f_package::load_dir;
use k2f_paint::{
    load_faces, rasterize_lockfile_page_rgb, render_lockfile_page_rgb, OFFICIAL_PNG_SCALE,
};
use serde_json::Value;

fn ms(d: Duration) -> String {
    format!("{:.3}", d.as_secs_f64() * 1000.0)
}

fn report(sample: &str, pages: usize, stages: CompileStageTimes, paint: Duration) {
    println!(
        "sample={sample} pages={pages} theme_parse_ms={} nfc_validate_ms={} font_library_ms={} text_measure_ms={} glyph_place_ms={} pagination_ms={} render_plan_ms={} content_hash_ms={} appearance_hash_ms={} paint_page_ms={} session_layout_ms={}",
        ms(stages.theme_parse),
        ms(stages.nfc_validate),
        ms(stages.font_library),
        ms(stages.text_measure),
        ms(stages.glyph_place),
        ms(stages.pagination),
        ms(stages.render_plan),
        ms(stages.content_hash),
        ms(stages.appearance_hash),
        ms(paint),
        ms(stages.session_layout()),
    );
}

/// Second raster of page 0. Face parsing and the first raster are not included.
fn paint_page(
    lock: &k2f_core::LockFile,
    fonts: &BTreeMap<String, Vec<u8>>,
    images: &BTreeMap<String, Vec<u8>>,
) -> Duration {
    let faces = load_faces(fonts).expect("parse embedded faces");
    let _warm = rasterize_lockfile_page_rgb(lock, 0, OFFICIAL_PNG_SCALE, &faces, images)
        .expect("rasterize page");
    let started = Instant::now();
    let (w, h, pixels) = rasterize_lockfile_page_rgb(lock, 0, OFFICIAL_PNG_SCALE, &faces, images)
        .expect("rasterize page");
    let elapsed = started.elapsed();
    assert_eq!(pixels.len(), (w as usize) * (h as usize) * 3);
    assert!(w > 100 && h > 100, "raster {w}x{h} is not a real page");
    assert!(
        pixels.iter().any(|byte| *byte != 255),
        "raster is blank white"
    );
    elapsed
}

fn roboto_fonts() -> BTreeMap<String, Vec<u8>> {
    let mut fonts = BTreeMap::new();
    fonts.insert("default".to_string(), common::font_bytes());
    fonts
}

fn letter_fixture() -> (String, String) {
    let dir = common::repo_root().join("tests/fixtures/cases/1_page_letter");
    (
        fs::read_to_string(dir.join("content.json")).unwrap(),
        fs::read_to_string(dir.join("theme.json")).unwrap(),
    )
}

fn time_content(content: &str, theme: &str, fonts: &BTreeMap<String, Vec<u8>>) -> TimedCompile {
    let manifest: Manifest = serde_json::from_str(content).expect("manifest");
    compile_outcome_timed(manifest, theme, fonts, None).unwrap_or_else(|e| panic!("compile: {e}"))
}

/// Second compile of the same document. The recorded row is not a cold start.
fn time_settled(content: &str, theme: &str, fonts: &BTreeMap<String, Vec<u8>>) -> TimedCompile {
    let _warm = time_content(content, theme, fonts);
    time_content(content, theme, fonts)
}

fn repeated_letter(repeats: usize, keep: bool) -> String {
    let (content, _) = letter_fixture();
    let doc: Value = serde_json::from_str(&content).unwrap();
    let children = doc["root"]["content"]["value"]["children"]
        .as_array()
        .unwrap();
    let mut out = Vec::new();
    for r in 0..repeats {
        for (i, child) in children.iter().enumerate() {
            let mut node = child.clone();
            node["id"] = Value::String(format!("n{r}_{i}"));
            if keep && i % 2 == 0 {
                node["keep_with_next"] = Value::Bool(true);
            }
            out.push(node);
        }
    }
    serde_json::json!({
        "title": if keep { "keep" } else { "pages" },
        "canvas_mode": "paged",
        "page_config": doc["page_config"],
        "root": {
            "id": "root",
            "role": "document",
            "content": { "type": "container", "value": { "children": out } }
        }
    })
    .to_string()
}

fn page_count(repeats: usize, keep: bool, theme: &str, fonts: &BTreeMap<String, Vec<u8>>) -> usize {
    let content = repeated_letter(repeats, keep);
    let manifest: Manifest = serde_json::from_str(&content).unwrap();
    compile_outcome(manifest, theme, fonts, None)
        .unwrap_or_else(|e| panic!("probe compile: {e}"))
        .lock
        .geometry
        .pages
        .len()
}

/// Repeat the real 1-page letter until the laid-out page count is near `target`.
fn near_pages(target: usize, keep: bool) -> (TimedCompile, BTreeMap<String, Vec<u8>>) {
    let (_, theme) = letter_fixture();
    let fonts = roboto_fonts();
    let mut repeats = 4usize;
    let mut pages = page_count(repeats, keep, &theme, &fonts);
    while pages < 2 && repeats < 128 {
        repeats *= 2;
        pages = page_count(repeats, keep, &theme, &fonts);
    }
    assert!(pages >= 2, "probe never left page 1 (repeats={repeats})");
    let lo = (target * 9 / 10).max(1);
    let hi = (target * 11 / 10).max(lo);
    let mut got = pages;
    for _ in 0..4 {
        repeats = ((repeats as f64) * (target as f64) / (got.max(1) as f64))
            .round()
            .max(1.0) as usize;
        got = page_count(repeats, keep, &theme, &fonts);
        if (lo..=hi).contains(&got) {
            break;
        }
    }
    let timed = time_settled(&repeated_letter(repeats, keep), &theme, &fonts);
    got = timed.outcome.lock.geometry.pages.len();
    assert!(
        (lo..=hi).contains(&got),
        "wanted ~{target} pages ({}..={hi}), got {got} from {repeats} letter repeats",
        lo
    );
    (timed, fonts)
}

fn time_package(
    rel: &str,
) -> (
    TimedCompile,
    BTreeMap<String, Vec<u8>>,
    BTreeMap<String, Vec<u8>>,
) {
    let pkg = load_dir(&common::repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
    let assets: HashMap<String, Vec<u8>> = pkg
        .assets
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let manifest = pkg.engine_manifest();
    let _warm = compile_outcome_timed(
        manifest.clone(),
        &pkg.theme_json,
        &pkg.fonts,
        Some(&assets),
    )
    .unwrap_or_else(|e| panic!("{rel}: {e}"));
    let timed = compile_outcome_timed(manifest, &pkg.theme_json, &pkg.fonts, Some(&assets))
        .unwrap_or_else(|e| panic!("{rel}: {e}"));
    (timed, pkg.fonts, pkg.assets)
}

#[test]
fn rasterize_matches_render_lockfile_page_rgb() {
    let fonts = roboto_fonts();
    let (content, theme) = letter_fixture();
    let timed = time_content(&content, &theme, &fonts);
    let images = BTreeMap::new();
    let full =
        render_lockfile_page_rgb(&timed.outcome.lock, 0, OFFICIAL_PNG_SCALE, &fonts, &images)
            .unwrap();
    let faces = load_faces(&fonts).unwrap();
    let raster =
        rasterize_lockfile_page_rgb(&timed.outcome.lock, 0, OFFICIAL_PNG_SCALE, &faces, &images)
            .unwrap();
    assert_eq!(full, raster);
    assert!(raster.2.iter().any(|byte| *byte != 255));
}

#[test]
#[ignore = "local stage timings; not a CI threshold"]
fn print_compile_stage_timings() {
    let fonts = roboto_fonts();
    let (content, theme) = letter_fixture();
    let one = time_settled(&content, &theme, &fonts);
    let one_pages = one.outcome.lock.geometry.pages.len();
    assert_eq!(one_pages, 1, "1_page_letter fixture");
    let paint = paint_page(&one.outcome.lock, &fonts, &BTreeMap::new());
    report("1_page", one_pages, one.stages, paint);

    let (ten, ten_fonts) = near_pages(10, false);
    let ten_pages = ten.outcome.lock.geometry.pages.len();
    let paint = paint_page(&ten.outcome.lock, &ten_fonts, &BTreeMap::new());
    report("about_10_pages", ten_pages, ten.stages, paint);

    let (fifty, fifty_fonts) = near_pages(50, false);
    let fifty_pages = fifty.outcome.lock.geometry.pages.len();
    let paint = paint_page(&fifty.outcome.lock, &fifty_fonts, &BTreeMap::new());
    report("about_50_pages", fifty_pages, fifty.stages, paint);

    let (zh, zh_fonts, zh_images) = time_package("examples/contract");
    let zh_pages = zh.outcome.lock.geometry.pages.len();
    assert!(zh_pages >= 1);
    let paint = paint_page(&zh.outcome.lock, &zh_fonts, &zh_images);
    report("chinese_contract", zh_pages, zh.stages, paint);

    let (table, table_fonts, table_images) = time_package("examples/invoice");
    let table_pages = table.outcome.lock.geometry.pages.len();
    assert!(table_pages >= 1);
    let paint = paint_page(&table.outcome.lock, &table_fonts, &table_images);
    report("table_invoice", table_pages, table.stages, paint);

    let (keep, keep_fonts) = near_pages(10, true);
    let keep_pages = keep.outcome.lock.geometry.pages.len();
    let paint = paint_page(&keep.outcome.lock, &keep_fonts, &BTreeMap::new());
    report("keep_with_next", keep_pages, keep.stages, paint);
}
