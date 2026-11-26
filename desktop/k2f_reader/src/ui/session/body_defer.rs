//! Dirty pages outside the window wait. The key paints the window and the caret
//! page, then clears every other dirty slot. Scroll paints a deferred page
//! before that page is shown. A quiet gap paints one off-screen page so the
//! queue does not run between keys. This queue is not [`Session::tick_page_paint`]:
//! that path rasters the disk lock.

use super::super::blit::page_in_window;
use super::super::coords::scaled_png_size;
use super::super::scroll::clamp_scroll;
use super::super::stack::{content_height, origin_y, page_tops, page_view};
use super::body_raster::{page_px, BodyPaint};
use super::Session;
use k2f_core::LayoutResult;
use std::time::{Duration, Instant};

/// Quiet time after a key before one off-screen page is rastered.
/// Shorter than the idle compile, and reset on every sync, so typing does not
/// wait on the rest of the queue.
const OFFSCREEN_GAP: Duration = Duration::from_millis(250);

impl Session {
    /// Pages whose dest rect meets the window for this geometry.
    /// Scroll is clamped the way [`Session::clamp_scroll`] will clamp it.
    pub(super) fn pages_on_screen(&self, geometry: &LayoutResult) -> Vec<usize> {
        let png: Vec<(u32, u32)> = geometry.pages.iter().map(page_px).collect();
        if png.is_empty() {
            return Vec::new();
        }
        let zoom = self.app.as_ref().map(|app| app.zoom()).unwrap_or(1.0);
        let scaled: Vec<(u32, u32)> = png
            .iter()
            .map(|&(w, h)| scaled_png_size(w, h, zoom))
            .collect();
        let heights: Vec<u32> = scaled.iter().map(|size| size.1).collect();
        let content_w = scaled.iter().map(|size| size.0).max().unwrap_or(0);
        let scroll_y = clamp_scroll(self.scroll_y, content_height(&heights), self.viewport_h());
        let scroll_x = clamp_scroll(
            self.scroll_x,
            f64::from(content_w),
            f64::from(self.viewport_w()),
        );
        let tops = page_tops(&heights);
        let inset = f64::from(self.inset_y());
        let win_w = self.win_w;
        let win_h = self.win_h;
        png.iter()
            .enumerate()
            .filter_map(|(index, &(w, h))| {
                let view = page_view(
                    win_w,
                    w,
                    h,
                    zoom,
                    origin_y(index, &tops, scroll_y, inset),
                    content_w,
                    scroll_x,
                );
                page_in_window(&view, win_w, win_h).then_some(index)
            })
            .collect()
    }

    pub(super) fn body_caret_page_index(&self) -> Option<usize> {
        let page = self.body.as_ref()?.caret_mark()?.page;
        let count = self
            .body
            .as_ref()
            .map(|body| body.shown_layout().geometry.pages.len())
            .unwrap_or(0);
        (page < count).then_some(page)
    }

    /// Dirty pages to raster before this call returns.
    ///
    /// A key paints the window and the caret page. `defer_offscreen` false
    /// paints the whole dirty set. That is the idle repair.
    pub(super) fn pages_for_this_sync(
        &self,
        next: &BodyPaint,
        dirty: &[usize],
        defer_offscreen: bool,
    ) -> Vec<usize> {
        if !defer_offscreen {
            return dirty.to_vec();
        }
        let visible = self.pages_on_screen(&next.geometry);
        let caret = self.body_caret_page_index();
        dirty
            .iter()
            .copied()
            .filter(|&index| visible.contains(&index) || caret == Some(index))
            .collect()
    }

    /// Raster deferred pages that are on screen now. Does not touch the
    /// sync's raster list; the caller records pages that belong to the key.
    pub(super) fn paint_visible_deferred(&mut self) -> Vec<usize> {
        let visible = self.deferred_window();
        let due: Vec<usize> = self
            .body_deferred
            .iter()
            .copied()
            .filter(|page| visible.contains(page))
            .collect();
        let mut done = Vec::new();
        for page in due {
            if let Err(err) = self.finish_deferred_page(page) {
                self.edit.set_error(err);
                break;
            }
            done.push(page);
        }
        if !done.is_empty() {
            self.arm_offscreen_prefetch();
        }
        done
    }

    /// One queued page from the session layout. Visible pages go first.
    ///
    /// Returns true only when that page is on screen, so the caller redraws.
    /// An off-screen page waits out a quiet gap and does not request another
    /// frame. A failure drops that index so the next key is not stuck behind it.
    pub fn tick_body_raster(&mut self) -> bool {
        let Some(page) = self.next_deferred_page() else {
            self.body_prefetch_at = None;
            return false;
        };
        let on_screen = self.deferred_window().contains(&page);
        if !on_screen && !self.body_prefetch_at.is_some_and(|at| at <= Instant::now()) {
            return false;
        }
        self.body_deferred.retain(|&index| index != page);
        match self.finish_deferred_kept(page) {
            Ok(()) => {
                self.arm_offscreen_prefetch();
                on_screen
            }
            Err(err) => {
                self.edit.set_error(err);
                self.arm_offscreen_prefetch();
                false
            }
        }
    }

    /// Next quiet moment for one off-screen page. Cleared when the queue is empty.
    pub(super) fn arm_offscreen_prefetch(&mut self) {
        self.body_prefetch_at = if self.body_deferred.is_empty() {
            None
        } else {
            Some(Instant::now() + OFFSCREEN_GAP)
        };
    }

    /// A deferred page intersects the window and still has no bitmap.
    pub(super) fn deferred_on_screen(&self) -> bool {
        if self.body_deferred.is_empty() {
            return false;
        }
        let visible = self.deferred_window();
        self.body_deferred.iter().any(|page| visible.contains(page))
    }

    fn next_deferred_page(&self) -> Option<usize> {
        if self.body_deferred.is_empty() {
            return None;
        }
        let visible = self.deferred_window();
        self.body_deferred
            .iter()
            .copied()
            .find(|page| visible.contains(page))
            .or_else(|| self.body_deferred.first().copied())
    }

    fn deferred_window(&self) -> Vec<usize> {
        match &self.body_paint {
            Some(paint) => self.pages_on_screen(&paint.geometry),
            None => Vec::new(),
        }
    }

    fn finish_deferred_page(&mut self, page: usize) -> Result<(), String> {
        self.body_deferred.retain(|&index| index != page);
        self.finish_deferred_kept(page)
    }

    fn finish_deferred_kept(&mut self, page: usize) -> Result<(), String> {
        let raster = self.raster_stored_page(page)?;
        let Some(slot) = self.pages.get_mut(page) else {
            return Err(format!("page {page} has no slot"));
        };
        slot.replace_baseline(raster);
        Ok(())
    }

    /// Pixels the deferred painter installs for `page`. Read-only.
    #[doc(hidden)]
    pub fn body_page_raster(&self, page: usize) -> Option<(u32, u32, Vec<u32>)> {
        let raster = self.raster_stored_page(page).ok()?;
        Some((raster.width, raster.height, raster.pixels))
    }

    /// Window pages for the layout on screen. Uses [`page_in_window`].
    #[doc(hidden)]
    pub fn body_window_pages(&self) -> Vec<usize> {
        self.deferred_window()
    }

    #[doc(hidden)]
    pub fn body_caret_page(&self) -> Option<usize> {
        self.body_caret_page_index()
    }

    #[doc(hidden)]
    pub fn body_deferred_pages(&self) -> &[usize] {
        &self.body_deferred
    }
}
