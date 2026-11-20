//! Idle comparison with a full `compile_outcome`.
//!
//! Hashes run here and on save, not on a key. A mismatch is an engine error:
//! the compile result replaces the cached geometry and render plan. State A,
//! the caret, and the package lock stay as they are.

use k2f_layout::{compile_outcome, CompileOutcome, LayoutMemory};

use crate::error::EditError;

use super::EditSession;

const ENGINE_GEOMETRY_DIVERGED: &str =
    "ENGINE_ERROR: session geometry diverged from compile_outcome";

impl EditSession {
    pub(crate) fn full_compile(&self) -> Result<CompileOutcome, EditError> {
        compile_outcome(
            self.package.engine_manifest(),
            &self.package.theme_json,
            &self.package.fonts,
            super::assets_arg(&self.assets),
        )
        .map_err(EditError::Layout)
    }

    pub(super) fn layout_matches(&self, outcome: &CompileOutcome) -> bool {
        outcome.lock.geometry == self.layout.geometry
            && outcome.lock.render_plan == self.layout.render_plan
    }

    /// `true` when the cached geometry and render plan already match compile.
    ///
    /// `false` means they differed. The full result is now showing, and
    /// [`Self::engine_fault`] keeps the engine error. The measurement cache
    /// is dropped so the next key does not resume from the bad result.
    pub fn reconcile_idle(&mut self) -> Result<bool, EditError> {
        let outcome = self.full_compile()?;
        if self.layout_matches(&outcome) {
            return Ok(true);
        }
        self.layout = k2f_layout::SessionLayout {
            geometry: outcome.lock.geometry,
            render_plan: outcome.lock.render_plan,
        };
        self.memory = LayoutMemory::new();
        self.engine_fault = Some(ENGINE_GEOMETRY_DIVERGED.to_string());
        Ok(false)
    }

    /// Recorded when an idle check had to replace the cached geometry.
    pub fn engine_fault(&self) -> Option<&str> {
        self.engine_fault.as_deref()
    }

    /// Stored text measurements. Zero after a mismatch drops the cache.
    #[doc(hidden)]
    pub fn text_measure_entries(&self) -> usize {
        self.memory.text_entry_count()
    }

    /// Pagination checkpoint the next key would resume. False after a mismatch.
    #[doc(hidden)]
    pub fn has_flow_checkpoint(&self) -> bool {
        self.memory.has_flow_checkpoint()
    }

    /// Shift the cached page origin by one milli-point.
    ///
    /// The idle-diff test uses this to prove a one-unit cache miss is caught.
    /// It does not change State A.
    #[doc(hidden)]
    pub fn corrupt_cached_unit(&mut self) {
        let page = self
            .layout
            .geometry
            .pages
            .first_mut()
            .expect("cached geometry has a page");
        page.root.x.0 += 1;
    }

    /// Shift the first paint rect by one milli-point. Geometry stays put.
    #[doc(hidden)]
    pub fn corrupt_cached_plan_unit(&mut self) {
        let op = self
            .layout
            .render_plan
            .pages
            .first_mut()
            .and_then(|page| page.ops.first_mut())
            .expect("cached render plan has an op");
        let rect = match op {
            k2f_core::PaintOp::BackdropBlur { rect, .. }
            | k2f_core::PaintOp::DrawBox { rect, .. }
            | k2f_core::PaintOp::DrawText { rect, .. }
            | k2f_core::PaintOp::DrawImage { rect, .. }
            | k2f_core::PaintOp::DrawTableReference { rect, .. } => rect,
            k2f_core::PaintOp::Unknown => panic!("cached render plan op has no rect"),
        };
        rect.x.0 += 1;
    }
}
