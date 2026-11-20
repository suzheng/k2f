//! After the editor has been quiet for a second, compare session geometry
//! with `compile_outcome`. A pre-edit is not quiet. The check is not on the
//! key path. A repair repaints with the existing page raster.

use super::Session;
use std::time::{Duration, Instant};

/// Quiet time after the last relayout before the idle compile.
const GEOMETRY_IDLE: Duration = Duration::from_secs(1);

impl Session {
    pub(super) fn clear_geometry_wait(&mut self) {
        self.geometry_checked = None;
        self.geometry_quiet = None;
    }

    /// When the event loop should wake to run [`Self::tick_geometry_check`].
    pub fn geometry_wake_at(&self) -> Option<Instant> {
        let (rev, since) = self.geometry_quiet?;
        let body = self.body.as_ref()?;
        if !self.is_editing() || !body.preedit().is_empty() {
            return None;
        }
        if body.relayout_count() != rev || self.geometry_checked == Some(rev) {
            return None;
        }
        Some(since + GEOMETRY_IDLE)
    }

    /// Shift cached geometry by one milli-point. The idle test uses this.
    #[doc(hidden)]
    pub fn corrupt_cached_unit(&mut self) {
        if let Some(body) = self.body.as_mut() {
            body.corrupt_cached_unit();
        }
    }

    /// Run the idle diff once the current relayout has been quiet.
    ///
    /// Returns true when the window should redraw (a repair or a compile error).
    pub fn tick_geometry_check(&mut self) -> bool {
        let Some(rev) = self.geometry_due() else {
            return false;
        };
        self.geometry_quiet = None;
        self.geometry_checked = Some(rev);
        let result = self
            .body
            .as_mut()
            .expect("a due check has a session")
            .reconcile_idle();
        match result {
            Ok(true) => false,
            Ok(false) => {
                let msg = self
                    .body
                    .as_ref()
                    .and_then(|body| body.engine_fault().map(str::to_string))
                    .unwrap_or_else(|| {
                        "ENGINE_ERROR: session geometry diverged from compile_outcome".to_string()
                    });
                self.edit.set_error(msg);
                self.sync_body(true);
                true
            }
            Err(err) => {
                self.edit.set_error(err.to_string());
                true
            }
        }
    }

    fn geometry_due(&mut self) -> Option<u64> {
        let body = self.body.as_ref()?;
        if !self.is_editing() {
            return None;
        }
        if !body.preedit().is_empty() {
            // Composition is not idle. The next quiet second starts after it ends.
            self.geometry_quiet = None;
            return None;
        }
        let rev = body.relayout_count();
        if self.geometry_checked == Some(rev) {
            self.geometry_quiet = None;
            return None;
        }
        match self.geometry_quiet {
            Some((armed, since)) if armed == rev && since.elapsed() >= GEOMETRY_IDLE => Some(rev),
            Some((armed, _)) if armed == rev => None,
            _ => {
                self.geometry_quiet = Some((rev, Instant::now()));
                None
            }
        }
    }
}
