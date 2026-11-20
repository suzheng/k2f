use crate::stage_time::{CompileStageTimes, OpenStageClock, Tick};
use crate::theme::Theme;
use crate::{LayoutContext, LayoutEngine};
use k2f_core::{
    canonical_json_string, engine_commit_sha, engine_version, hash_appearance_binding,
    hash_manifest_semantic, validate_manifest_node_ids, validate_manifest_running_blocks,
    validate_semantic_tree, validate_semantic_tree_with_theme_vocab, AppearanceHashInput,
    AssetsMap, CanvasMode, LockFile, Manifest, PageConfig, Pt, SemanticNode, ThemeVocab,
};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub fn compile_chunk(
    content_json: &str,
    theme_json: &str,
    font_data: &[u8],
    assets: Option<&AssetsMap>,
) -> Result<String, String> {
    if font_data.is_empty() {
        return Err(
            "Missing embedded font blob (font_data is empty). Deterministic rendering requires embedded fonts."
                .to_string(),
        );
    }
    let mut fonts = BTreeMap::new();
    fonts.insert("default".to_string(), font_data.to_vec());
    compile_chunk_with_fonts(content_json, theme_json, &fonts, assets)
}

pub fn compile_chunk_with_fonts(
    content_json: &str,
    theme_json: &str,
    fonts: &BTreeMap<String, Vec<u8>>,
    assets: Option<&AssetsMap>,
) -> Result<String, String> {
    let manifest = parse_content_json(content_json)?;
    let lock = compile_outcome(manifest, theme_json, fonts, assets)?.lock;
    canonical_json_string(&lock).map_err(|e| format!("Serialization error: {e}"))
}

pub struct CompileOutcome {
    pub lock: LockFile,
    pub diags: Vec<crate::slack::LayoutDiag>,
}

/// `CompileOutcome` plus per-stage wall time. Geometry and render plan match `compile_outcome`.
pub struct TimedCompile {
    pub outcome: CompileOutcome,
    pub stages: CompileStageTimes,
}

pub fn compile_manifest(
    manifest: Manifest,
    theme_json: &str,
    fonts: &BTreeMap<String, Vec<u8>>,
    assets: Option<&AssetsMap>,
) -> Result<LockFile, String> {
    Ok(compile_outcome(manifest, theme_json, fonts, assets)?.lock)
}

pub fn compile_outcome(
    manifest: Manifest,
    theme_json: &str,
    fonts: &BTreeMap<String, Vec<u8>>,
    assets: Option<&AssetsMap>,
) -> Result<CompileOutcome, String> {
    Ok(compile_inner(manifest, theme_json, fonts, assets, false)?.outcome)
}

pub fn compile_outcome_timed(
    manifest: Manifest,
    theme_json: &str,
    fonts: &BTreeMap<String, Vec<u8>>,
    assets: Option<&AssetsMap>,
) -> Result<TimedCompile, String> {
    compile_inner(manifest, theme_json, fonts, assets, true)
}

fn compile_inner(
    mut manifest: Manifest,
    theme_json: &str,
    fonts: &BTreeMap<String, Vec<u8>>,
    assets: Option<&AssetsMap>,
    record: bool,
) -> Result<TimedCompile, String> {
    if !fonts.keys().any(|p| k2f_core::is_font_face_path(p)) {
        return Err("FONT_MISSING: package has no embedded fonts under assets/fonts/".to_string());
    }

    let tick = Tick::start(record);
    let theme_value: serde_json::Value =
        serde_json::from_str(theme_json).map_err(|e| format!("Theme JSON error: {e}"))?;
    let theme: Theme = serde_json::from_value(theme_value.clone())
        .map_err(|e| format!("Theme JSON error: {e}"))?;
    let theme_vocab: ThemeVocab =
        serde_json::from_value(theme_value).map_err(|e| format!("Theme JSON error: {e}"))?;
    let theme_parse = tick.elapsed();

    let tick = Tick::start(record);
    manifest = crate::session::prepare_manifest_for_layout(manifest, assets)?;

    validate_semantic_tree(&manifest.root).map_err(|e| format!("Content validation error: {e}"))?;
    validate_semantic_tree_with_theme_vocab(&manifest.root, &theme_vocab)
        .map_err(|e| format!("Content validation error: {e}"))?;
    validate_manifest_running_blocks(&manifest, &theme_vocab)
        .map_err(|e| format!("Content validation error: {e}"))?;
    validate_manifest_node_ids(&manifest).map_err(|e| format!("Content validation error: {e}"))?;
    let nfc_validate = tick.elapsed();

    let tick = Tick::start(record);
    let font_lib = crate::fonts::load_font_library(fonts)?;
    crate::fonts::validate_theme_fonts(&theme, &font_lib)?;
    let font_library = tick.elapsed();

    let clock = record.then(|| Rc::new(RefCell::new(OpenStageClock::new())));
    let mut ctx = LayoutContext::new(&font_lib, &theme);
    ctx.phases = clock.clone();
    let tick = Tick::start(record);
    let layout_result = LayoutEngine::layout(&manifest, &ctx)?;
    let layout = tick.elapsed();

    let mut stages = clock
        .as_ref()
        .map(|clock| clock.borrow().times)
        .unwrap_or_default();
    stages.theme_parse = theme_parse;
    stages.nfc_validate = nfc_validate;
    stages.font_library = font_library;
    stages.layout = layout;

    let mut diags = crate::slack::layout_slack_diags(&manifest, &layout_result, &theme);
    diags.extend(crate::slack::content_overflow_diags(
        &manifest,
        &layout_result,
        &theme,
    ));
    for warning in crate::fonts::font_synthetic_warnings(&theme, &font_lib) {
        diags.push(crate::slack::font_synthetic_diag(
            &warning.family,
            &warning.unused_face,
        ));
    }

    let tick = Tick::start(record);
    let render_plan = crate::render_plan::build_render_plan(&manifest, &layout_result, &theme)?;
    stages.render_plan = tick.elapsed();

    let tick = Tick::start(record);
    let content_hash = hash_manifest_semantic(&manifest);
    stages.content_hash = tick.elapsed();

    let tick = Tick::start(record);
    let appearance_hash = hash_appearance_binding(&AppearanceHashInput {
        content_hash: &content_hash,
        theme_json,
        fonts,
        page_config: &manifest.page_config,
        engine_version: engine_version(),
        engine_commit_sha: engine_commit_sha(),
    })?;
    stages.appearance_hash = tick.elapsed();

    Ok(TimedCompile {
        outcome: CompileOutcome {
            lock: LockFile {
                engine_version: engine_version().to_string(),
                engine_commit_sha: engine_commit_sha().to_string(),
                content_hash,
                appearance_hash,
                geometry: layout_result,
                render_plan,
            },
            diags,
        },
        stages,
    })
}

fn parse_content_json(content_json: &str) -> Result<Manifest, String> {
    let mut deserializer = serde_json::Deserializer::from_str(content_json);
    deserializer.disable_recursion_limit();
    match Manifest::deserialize(&mut deserializer) {
        Ok(m) => Ok(m),
        Err(_) => {
            let mut d2 = serde_json::Deserializer::from_str(content_json);
            d2.disable_recursion_limit();
            let node = SemanticNode::deserialize(&mut d2)
                .map_err(|e| format!("Content JSON error: {e}"))?;
            Ok(Manifest {
                title: "Untitled".to_string(),
                canvas_mode: CanvasMode::Paged,
                page_config: PageConfig {
                    width: Pt(595000),
                    height: Pt(842000),
                    margin: [Pt(72000); 4],
                },
                root: node,
                running_blocks: vec![],
            })
        }
    }
}
