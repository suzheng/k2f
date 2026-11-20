//! Full layout for an edit session.
//!
//! Same `LayoutEngine::layout` and `build_render_plan` as `compile_outcome`.
//! No ZIP, no canonical lock JSON, no content or appearance hash.
//! Asset rows are expanded and NFC'd on a copy, matching compile's layout input.
//! Id checks stay in `k2f_edit`. A pre-edit splices onto that copy and then calls
//! [`layout_prepared_manifest`], so the temporary string is not normalized.
//!
//! [`LayoutMemory`] keeps `TextLayout` values and pagination checkpoints across
//! calls. An empty memory runs today's full layout. `dirty` is the caller's
//! invalidated node ids; pagination restarts at that keep group and stops only
//! when the checkpoint matches after the dirty range.

mod cache;
mod flow_log;
mod resume;

use std::cell::RefCell;
use std::rc::Rc;

pub(crate) use cache::{memory_is_outer, remember, MemoryInner};
pub(crate) use resume::paginate_recorded;

use super::render_plan::build_render_plan;
use super::{LayoutContext, LayoutEngine};
use k2f_core::{
    expand_manifest_tables_with_assets, normalize_manifest_nfc, semantic_tree_needs_assets,
    AssetsMap, LayoutResult, Manifest, RenderPlan,
};
use k2f_text::FontLibrary;

pub use cache::LayoutMemory;

pub(crate) type SessionCache = Rc<RefCell<MemoryInner>>;

#[derive(Debug, Clone, PartialEq)]
pub struct SessionLayout {
    pub geometry: LayoutResult,
    pub render_plan: RenderPlan,
}

const ASSET_REQUIRED: &str =
    "Asset-backed table data requires compile_chunk_with_assets (an explicit assets map).";

/// Expand asset tables and NFC the copy compile would lay out.
///
/// `manifest` is moved. The caller's State A is unchanged.
pub fn prepare_manifest_for_layout(
    mut manifest: Manifest,
    assets: Option<&AssetsMap>,
) -> Result<Manifest, String> {
    if let Some(assets) = assets {
        k2f_core::validate_svg_assets(assets)?;
        manifest = expand_manifest_tables_with_assets(&manifest, assets)?;
    } else if semantic_tree_needs_assets(&manifest.root) {
        return Err(ASSET_REQUIRED.into());
    }
    normalize_manifest_nfc(&mut manifest);
    Ok(manifest)
}

/// Layout a manifest already returned by [`prepare_manifest_for_layout`].
pub fn layout_prepared_manifest(
    manifest: &Manifest,
    ctx: &LayoutContext<'_>,
) -> Result<SessionLayout, String> {
    let geometry = LayoutEngine::layout(manifest, ctx)?;
    let render_plan = build_render_plan(manifest, &geometry, ctx.theme)?;
    Ok(SessionLayout {
        geometry,
        render_plan,
    })
}

pub fn layout_session(
    manifest: &Manifest,
    ctx: &LayoutContext<'_>,
    assets: Option<&AssetsMap>,
) -> Result<SessionLayout, String> {
    let manifest = prepare_manifest_for_layout(manifest.clone(), assets)?;
    layout_prepared_manifest(&manifest, ctx)
}

/// Session layout. `dirty == None` re-paginates every top-level item and still
/// reuses text measurements. `commit_flow` is false for a pre-edit preview.
pub fn layout_with_memory(
    manifest: &Manifest,
    fonts: &FontLibrary,
    theme: &super::Theme,
    memory: &LayoutMemory,
    dirty: Option<&[String]>,
    commit_flow: bool,
) -> Result<SessionLayout, String> {
    memory.begin(fonts, dirty, commit_flow);
    let mut guard = PassGuard {
        memory,
        ok: false,
    };
    let ctx = LayoutContext::new(fonts, theme).with_memory(memory.handle());
    let result = layout_prepared_manifest(manifest, &ctx);
    guard.ok = result.is_ok();
    result
}

struct PassGuard<'a> {
    memory: &'a LayoutMemory,
    ok: bool,
}

impl Drop for PassGuard<'_> {
    fn drop(&mut self) {
        self.memory.finish(self.ok);
    }
}
