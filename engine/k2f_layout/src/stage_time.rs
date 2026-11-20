//! Wall-clock stages for `compile_outcome_timed`.
//!
//! Layout sub-stages use this same struct. `text_measure` sums `layout_text`
//! and `layout_code_block` (wrap measurement, including the shaping done to
//! get widths). `glyph_place` sums `push_shaped_run`, the second shape while
//! placing glyphs. `pagination` is the outermost `paginate_flow_items` with
//! that text time removed, so glyph placement inside the flow stays in it.
//! Running-block glyph placement happens after that span, so it stays in
//! `glyph_place` and in `layout`, not in `pagination`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// One timed compile. Durations are local measurements, not a CI threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompileStageTimes {
    pub theme_parse: Duration,
    pub nfc_validate: Duration,
    pub font_library: Duration,
    pub layout: Duration,
    pub text_measure: Duration,
    /// Second rustybuzz pass in `push_shaped_run`. Included in `pagination`
    /// when the call is inside `paginate_flow_items`.
    pub glyph_place: Duration,
    pub pagination: Duration,
    pub render_plan: Duration,
    pub content_hash: Duration,
    pub appearance_hash: Duration,
}

impl CompileStageTimes {
    pub fn recorded(self) -> [(&'static str, Duration); 10] {
        [
            ("theme_parse", self.theme_parse),
            ("nfc_validate", self.nfc_validate),
            ("font_library", self.font_library),
            ("layout", self.layout),
            ("text_measure", self.text_measure),
            ("glyph_place", self.glyph_place),
            ("pagination", self.pagination),
            ("render_plan", self.render_plan),
            ("content_hash", self.content_hash),
            ("appearance_hash", self.appearance_hash),
        ]
    }

    /// `LayoutEngine::layout` plus `build_render_plan`.
    /// Fonts and theme are already held. ZIP, canonical JSON, and hashes are not included.
    pub fn session_layout(self) -> Duration {
        self.layout + self.render_plan
    }
}

pub(crate) struct OpenStageClock {
    pub times: CompileStageTimes,
    pagination_depth: u32,
}

impl OpenStageClock {
    pub(crate) fn new() -> Self {
        Self {
            times: CompileStageTimes::default(),
            pagination_depth: 0,
        }
    }

    pub(crate) fn add_text(&mut self, elapsed: Duration) {
        self.times.text_measure += elapsed;
    }

    pub(crate) fn add_glyph_place(&mut self, elapsed: Duration) {
        self.times.glyph_place += elapsed;
    }

    fn enter_pagination(&mut self) -> (bool, Duration) {
        self.pagination_depth += 1;
        (self.pagination_depth == 1, self.times.text_measure)
    }

    fn leave_pagination(&mut self, outermost: bool, started: Instant, text_at_start: Duration) {
        self.pagination_depth = self.pagination_depth.saturating_sub(1);
        if outermost {
            let text_during = self.times.text_measure.saturating_sub(text_at_start);
            self.times.pagination += started.elapsed().saturating_sub(text_during);
        }
    }
}

/// Times the outermost `paginate_flow_items`, excluding `layout_text` inside it.
pub(crate) struct PaginationSpan {
    clock: Rc<RefCell<OpenStageClock>>,
    outermost: bool,
    started: Instant,
    text_at_start: Duration,
}

impl PaginationSpan {
    pub(crate) fn enter(clock: &Rc<RefCell<OpenStageClock>>) -> Self {
        let (outermost, text_at_start) = clock.borrow_mut().enter_pagination();
        Self {
            clock: Rc::clone(clock),
            outermost,
            started: Instant::now(),
            text_at_start,
        }
    }
}

impl Drop for PaginationSpan {
    fn drop(&mut self) {
        self.clock
            .borrow_mut()
            .leave_pagination(self.outermost, self.started, self.text_at_start);
    }
}

/// Records `body` on `phases` when a timed compile is active.
/// The untimed path does not read the clock.
pub(crate) fn time_stage<T>(
    phases: &Option<Rc<RefCell<OpenStageClock>>>,
    add: fn(&mut OpenStageClock, Duration),
    body: impl FnOnce() -> T,
) -> T {
    let Some(clock) = phases else {
        return body();
    };
    let started = Instant::now();
    let result = body();
    add(&mut clock.borrow_mut(), started.elapsed());
    result
}

pub(crate) struct Tick(Option<Instant>);

impl Tick {
    pub(crate) fn start(record: bool) -> Self {
        Self(record.then(Instant::now))
    }

    pub(crate) fn elapsed(self) -> Duration {
        self.0.map(|start| start.elapsed()).unwrap_or_default()
    }
}
