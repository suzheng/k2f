//! Stage timings must describe the same compile `compile_outcome` already does.
//! Milliseconds are not asserted here; the ignored paint test prints those.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use k2f_core::{
    canonical_json_string, CanvasMode, CodeBlockValue, GeometryNode, LockFile, Manifest,
    NodeContent, PageConfig, Pt, RunningBlockNode, RunningBlockPosition, SemanticNode,
};
use k2f_layout::{compile_outcome, compile_outcome_timed, LayoutEngine, TimedCompile};

fn letter_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/cases/1_page_letter")
}

fn manifest_from_content(content: &str) -> Manifest {
    if let Ok(manifest) = serde_json::from_str::<Manifest>(content) {
        return manifest;
    }
    let node: SemanticNode = serde_json::from_str(content).expect("semantic node");
    // Same wrap as `parse_content_json` when the fixture is a bare node.
    Manifest {
        title: "Untitled".into(),
        canvas_mode: CanvasMode::Paged,
        page_config: PageConfig {
            width: Pt(595000),
            height: Pt(842000),
            margin: [Pt(72000); 4],
        },
        root: node,
        running_blocks: vec![],
    }
}

fn assert_same_compile(
    manifest: &Manifest,
    theme: &str,
    fonts: &BTreeMap<String, Vec<u8>>,
) -> TimedCompile {
    let plain = compile_outcome(manifest.clone(), theme, fonts, None).unwrap();
    let timed = compile_outcome_timed(manifest.clone(), theme, fonts, None).unwrap();
    assert_eq!(plain.lock.geometry, timed.outcome.lock.geometry);
    assert_eq!(plain.lock.render_plan, timed.outcome.lock.render_plan);
    assert_eq!(plain.lock.content_hash, timed.outcome.lock.content_hash);
    assert_eq!(
        plain.lock.appearance_hash,
        timed.outcome.lock.appearance_hash
    );
    assert_eq!(plain.diags, timed.outcome.diags);
    assert_eq!(
        canonical_json_string(&plain.lock).unwrap(),
        canonical_json_string(&timed.outcome.lock).unwrap()
    );
    for (name, elapsed) in timed.stages.recorded() {
        assert!(
            elapsed > Duration::ZERO,
            "stage {name} was not recorded ({elapsed:?})"
        );
    }
    assert!(timed.stages.text_measure <= timed.stages.layout);
    assert!(timed.stages.glyph_place <= timed.stages.layout);
    assert!(timed.stages.pagination <= timed.stages.layout);
    assert!(timed.stages.text_measure + timed.stages.pagination <= timed.stages.layout);
    timed
}

/// Body flow places glyphs inside `paginate_flow_items`, so the second shape
/// is part of pagination. Running blocks place glyphs after that span.
fn assert_timed_matches(
    manifest: &Manifest,
    theme: &str,
    fonts: &BTreeMap<String, Vec<u8>>,
) -> TimedCompile {
    let timed = assert_same_compile(manifest, theme, fonts);
    assert!(
        timed.stages.glyph_place <= timed.stages.pagination,
        "glyph_place {:?} exceeded pagination {:?}",
        timed.stages.glyph_place,
        timed.stages.pagination
    );
    timed
}

fn roboto() -> Vec<u8> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/Roboto-Regular.ttf");
    fs::read(path).expect("vendored Roboto-Regular.ttf")
}

#[test]
fn timed_compile_records_stages_and_matches_compile_outcome() {
    let dir = letter_dir();
    let content = fs::read_to_string(dir.join("content.json")).unwrap();
    let theme = fs::read_to_string(dir.join("theme.json")).unwrap();
    let font = roboto();
    let manifest: Manifest = serde_json::from_str(&content).unwrap();
    let mut fonts = BTreeMap::new();
    fonts.insert("default".to_string(), font.clone());

    let timed = assert_timed_matches(&manifest, &theme, &fonts);

    let chunk = LayoutEngine::compile_chunk(&content, &theme, &font).unwrap();
    assert_eq!(chunk, canonical_json_string(&timed.outcome.lock).unwrap());

    let golden: LockFile =
        serde_json::from_str(&fs::read_to_string(dir.join("golden.geometry.K2F.lock")).unwrap())
            .unwrap();
    let actual: LockFile = serde_json::from_str(&chunk).unwrap();
    assert_eq!(actual.content_hash, golden.content_hash);
    assert_eq!(actual.geometry, golden.geometry);
    assert_eq!(actual.render_plan, golden.render_plan);

    let lock_value: serde_json::Value =
        serde_json::from_str(&canonical_json_string(&timed.outcome.lock).unwrap()).unwrap();
    let mut keys: Vec<_> = lock_value.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "appearance_hash".to_string(),
            "content_hash".to_string(),
            "engine_commit_sha".to_string(),
            "engine_version".to_string(),
            "geometry".to_string(),
            "render_plan".to_string(),
        ]
    );

    let names: Vec<_> = timed
        .stages
        .recorded()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(
        names,
        vec![
            "theme_parse",
            "nfc_validate",
            "font_library",
            "layout",
            "text_measure",
            "glyph_place",
            "pagination",
            "render_plan",
            "content_hash",
            "appearance_hash",
        ]
    );
    assert_eq!(
        timed.stages.session_layout(),
        timed.stages.layout + timed.stages.render_plan
    );
    assert!(!timed.outcome.lock.geometry.pages.is_empty());
    assert_eq!(
        timed.outcome.lock.geometry.pages.len(),
        timed.outcome.lock.render_plan.pages.len()
    );
}

#[test]
fn basic_table_golden_lock_is_unchanged() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/cases/strict_table_basic_grid");
    let content = fs::read_to_string(dir.join("content.json")).unwrap();
    let theme = fs::read_to_string(dir.join("theme.json")).unwrap();
    let golden: LockFile =
        serde_json::from_str(&fs::read_to_string(dir.join("golden.geometry.K2F.lock")).unwrap())
            .unwrap();
    let chunk = LayoutEngine::compile_chunk(&content, &theme, &roboto()).unwrap();
    let actual: LockFile = serde_json::from_str(&chunk).unwrap();
    assert_eq!(actual.content_hash, golden.content_hash);
    assert_eq!(actual.geometry, golden.geometry);
    assert_eq!(actual.render_plan, golden.render_plan);

    let manifest = manifest_from_content(&content);
    let mut fonts = BTreeMap::new();
    fonts.insert("default".to_string(), roboto());
    let timed = assert_timed_matches(&manifest, &theme, &fonts);
    assert_eq!(canonical_json_string(&timed.outcome.lock).unwrap(), chunk);
}

#[test]
fn timed_keep_with_next_matches_compile_outcome() {
    let dir = letter_dir();
    let theme = fs::read_to_string(dir.join("theme.json")).unwrap();
    let mut manifest =
        manifest_from_content(&fs::read_to_string(dir.join("content.json")).unwrap());
    let NodeContent::Container { children } = &mut manifest.root.content else {
        panic!("letter root is a container");
    };
    assert!(children.len() >= 2);
    children[0].keep_with_next = true;
    let mut fonts = BTreeMap::new();
    fonts.insert("default".to_string(), roboto());
    assert_timed_matches(&manifest, &theme, &fonts);
}

#[test]
fn timed_code_block_measures_text_inside_pagination() {
    let (theme, mut manifest) = letter_theme_and_manifest();
    let NodeContent::Container { children } = &mut manifest.root.content else {
        panic!("letter root is a container");
    };
    children.clear();
    children.push(SemanticNode {
        id: "code1".into(),
        role: "code_block".into(),
        content: NodeContent::CodeBlock(CodeBlockValue::Text("alpha\nbeta\n".into())),
        ..SemanticNode::default()
    });
    let mut fonts = BTreeMap::new();
    fonts.insert("default".to_string(), roboto());
    let timed = assert_timed_matches(&manifest, &theme, &fonts);
    assert!(timed.outcome.lock.geometry.pages.len() >= 1);
}

#[test]
fn timed_running_header_matches_compile_outcome() {
    let (theme, mut manifest) = letter_theme_and_manifest();
    manifest.running_blocks.push(RunningBlockNode {
        position: RunningBlockPosition::Header,
        node: SemanticNode {
            id: "running.header".into(),
            role: "header".into(),
            content: NodeContent::Text("Page {{page_current}} of {{page_total}}".into()),
            ..SemanticNode::default()
        },
    });
    let mut fonts = BTreeMap::new();
    fonts.insert("default".to_string(), roboto());
    let timed = assert_same_compile(&manifest, &theme, &fonts);
    assert!(
        timed
            .outcome
            .lock
            .geometry
            .pages
            .iter()
            .any(|page| contains_id(&page.root, "running.header")),
        "running header was not placed"
    );
}

fn letter_theme_and_manifest() -> (String, Manifest) {
    let dir = letter_dir();
    let theme = fs::read_to_string(dir.join("theme.json")).unwrap();
    let manifest = manifest_from_content(&fs::read_to_string(dir.join("content.json")).unwrap());
    (theme, manifest)
}

fn contains_id(node: &GeometryNode, id: &str) -> bool {
    node.id == id || node.children.iter().any(|child| contains_id(child, id))
}
