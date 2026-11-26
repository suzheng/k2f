//! Keep lock bitmaps that did not change, and paint the rest one page per turn.

use super::super::blit::page_in_window;
use super::super::page_slot::PageSlot;
use super::super::raster::Raster;
use super::super::stack::page_at_scroll;
use super::page_key::page_unchanged;
use super::Session;
use k2f_paint::{pt_to_px_u32, OpenedDocument, OFFICIAL_PNG_SCALE};
use std::time::Instant;

impl Session {
    pub fn pending_page_paints(&self) -> usize {
        self.pending_pages.len()
    }

    /// Wake now for a lock page that still shows the previous bitmap, or a body
    /// page that is on screen with no bitmap. Off-screen body pages wait out a
    /// quiet gap so filling that queue does not run between keys.
    pub fn page_paint_wake_at(&self) -> Option<Instant> {
        if !self.pending_pages.is_empty() || self.deferred_on_screen() {
            return Some(Instant::now());
        }
        self.body_prefetch_at
    }

    /// Paint one dirty page. Visible pages go first. A failed page stays stale.
    pub fn tick_page_paint(&mut self) -> bool {
        self.promote_visible();
        let Some(page) = self.pending_pages.first().copied() else {
            return false;
        };
        self.pending_pages.remove(0);
        let old_h = self.pages.get(page).map(|slot| slot.layout_size().1);
        let Some(slot) = self.paint_baseline(page) else {
            eprintln!("reload: page {page} stayed on the previous bitmap");
            return false;
        };
        let new_h = slot.layout_size().1;
        let Some(dst) = self.pages.get_mut(page) else {
            return false;
        };
        *dst = slot;
        self.note_painted_height(page, old_h.unwrap_or(new_h), new_h);
        true
    }

    pub(super) fn paint_baseline(&self, page: usize) -> Option<PageSlot> {
        let (w, h, rgb) = self
            .app
            .as_ref()?
            .doc()
            .render_page_rgb(page, OFFICIAL_PNG_SCALE)
            .ok()?;
        Some(PageSlot::from_baseline(Raster::from_rgb(w, h, &rgb)))
    }

    /// Reuse bitmaps whose lock page is unchanged. `previous` is the document just replaced.
    pub(super) fn adopt_open(
        &mut self,
        previous: &OpenedDocument,
        saved_page: usize,
        saved_scroll: f64,
    ) {
        self.zoom_changed_at = None;
        let reusable = !self.body_raster;
        let decisions = self.page_decisions(previous, reusable);
        let mut old_pages = std::mem::take(&mut self.pages);
        let mut prior = old_pages.drain(..);
        let mut pages = Vec::with_capacity(decisions.len());
        let mut dirty = Vec::new();
        for (i, keep) in decisions.into_iter().enumerate() {
            let slot = prior.next();
            if keep {
                if let Some(slot) = slot {
                    pages.push(slot);
                    continue;
                }
            }
            dirty.push(i);
            if reusable {
                if let Some(slot) = slot {
                    pages.push(slot);
                    continue;
                }
            }
            pages.push(self.blank_page(i));
        }
        self.pages = pages;
        self.pending_pages = dirty;
        let page = saved_page.min(self.pages.len().saturating_sub(1));
        self.restore_reading_page(page, saved_scroll);
        self.order_pending();
    }

    fn page_decisions(&self, previous: &OpenedDocument, reusable: bool) -> Vec<bool> {
        let Some(app) = self.app.as_ref() else {
            return Vec::new();
        };
        let new = app.doc();
        let fonts_same = previous.fonts() == new.fonts();
        (0..new.page_count())
            .map(|i| reusable && fonts_same && page_unchanged(previous, new, i))
            .collect()
    }

    fn blank_page(&self, page: usize) -> PageSlot {
        let (w, h) = self
            .app
            .as_ref()
            .and_then(|app| app.doc().lock())
            .and_then(|lock| lock.geometry.pages.get(page))
            .map(|page| {
                (
                    pt_to_px_u32(page.width, OFFICIAL_PNG_SCALE).max(1),
                    pt_to_px_u32(page.height, OFFICIAL_PNG_SCALE).max(1),
                )
            })
            .unwrap_or((1, 1));
        PageSlot::from_baseline(Raster::blank(w, h, 0x00FF_FFFF))
    }

    fn restore_reading_page(&mut self, page: usize, scroll: f64) {
        if self.pages.is_empty() {
            self.scroll_y = 0.0;
            self.nav_page = 0;
            self.paint_anchor = None;
            return;
        }
        self.scroll_y = scroll;
        self.clamp_scroll();
        let landed = page_at_scroll(self.scroll_y, self.viewport_h(), &self.tops());
        if landed == page {
            self.nav_page = page;
            if let Some(app) = self.app.as_mut() {
                app.set_page(page);
            }
        } else {
            self.pin_anchor(page);
        }
        self.paint_anchor = Some(page);
    }

    pub(super) fn place_on_page(&mut self, page: usize) {
        if self.app.is_none() {
            return;
        }
        self.close_export_menu();
        let tops = self.tops();
        if page >= tops.len() {
            return;
        }
        self.pin_anchor(page);
        self.clear_drag();
        self.paint_visible_deferred();
    }

    fn pin_anchor(&mut self, page: usize) {
        let tops = self.tops();
        if page >= tops.len() {
            return;
        }
        self.scroll_y = super::super::scroll::clamp_scroll(
            tops[page],
            self.content_height(),
            self.viewport_h(),
        );
        self.nav_page = page;
        if let Some(app) = self.app.as_mut() {
            app.set_page(page);
        }
    }

    fn note_painted_height(&mut self, page: usize, old_h: u32, new_h: u32) {
        if old_h == new_h {
            return;
        }
        let Some(anchor) = self.paint_anchor else {
            self.clamp_scroll();
            self.sync_page();
            return;
        };
        if page < anchor {
            self.pin_anchor(anchor);
            return;
        }
        self.clamp_scroll();
        let landed = page_at_scroll(self.scroll_y, self.viewport_h(), &self.tops());
        if landed != anchor {
            self.pin_anchor(anchor);
        } else {
            self.nav_page = anchor;
            if let Some(app) = self.app.as_mut() {
                app.set_page(anchor);
            }
        }
    }

    fn order_pending(&mut self) {
        let views = self.all_views(self.win_w, self.win_h);
        let win_w = self.win_w;
        let win_h = self.win_h;
        let anchor = self.paint_anchor;
        self.pending_pages.sort_by_key(|page| {
            let visible = views
                .get(*page)
                .is_some_and(|view| page_in_window(view, win_w, win_h));
            let rank = if visible {
                0
            } else if Some(*page) == anchor {
                1
            } else {
                2
            };
            (rank, *page)
        });
    }

    fn promote_visible(&mut self) {
        if self.pending_pages.len() < 2 {
            return;
        }
        let views = self.all_views(self.win_w, self.win_h);
        let win_w = self.win_w;
        let win_h = self.win_h;
        let Some(pos) = self.pending_pages.iter().position(|page| {
            views
                .get(*page)
                .is_some_and(|view| page_in_window(view, win_w, win_h))
        }) else {
            return;
        };
        let page = self.pending_pages.remove(pos);
        self.pending_pages.insert(0, page);
    }
}
