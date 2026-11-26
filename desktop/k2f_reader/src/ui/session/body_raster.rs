//! Keep a body-page bitmap only when that page's geometry and paint ops
//! still match the frame those pixels came from.
//!
//! The first edit compares with the open lock. Later edits compare with the
//! layout just painted. Slots are resized to the new page count first; an
//! index is kept only when [`layout_page_unchanged`] passes. A key rasters
//! the window and the caret page. Other dirty slots lose their pixels and
//! wait. Fonts are parsed once for the pages painted in that call.

use super::super::page_slot::PageSlot;
use super::super::raster::Raster;
use super::page_key::layout_page_unchanged;
use super::Session;
use k2f_core::{LayoutResult, Page, RenderPlan};
use k2f_paint::{pt_to_px_u32, OFFICIAL_PNG_SCALE};

pub(super) struct BodyPaint {
    pub(super) geometry: LayoutResult,
    pub(super) plan: RenderPlan,
}

pub(super) fn page_px(page: &Page) -> (u32, u32) {
    (
        pt_to_px_u32(page.width, OFFICIAL_PNG_SCALE).max(1),
        pt_to_px_u32(page.height, OFFICIAL_PNG_SCALE).max(1),
    )
}

impl Session {
    /// Raster dirty pages. `defer_offscreen` leaves pages outside the window,
    /// except the caret page, with no bitmap. Unchanged slots stay, including
    /// their display layer.
    pub(super) fn raster_body_pages(&mut self, defer_offscreen: bool) -> Result<(), String> {
        if self.body.is_none() {
            self.pages.clear();
            self.body_paint = None;
            self.last_body_rasters.clear();
            self.body_deferred.clear();
            self.body_prefetch_at = None;
            return Ok(());
        }
        let next = self.shown_body_paint();
        let dirty = self.pages_to_raster(&next);
        let now = self.pages_for_this_sync(&next, &dirty, defer_offscreen);
        let later = dirty
            .iter()
            .copied()
            .filter(|index| !now.contains(index))
            .collect::<Vec<_>>();
        let painted = self.paint_body_indices(&next, &now)?;
        self.install_body_pages(&next, painted, &later);
        self.last_body_rasters = now;
        self.last_body_rasters.sort_unstable();
        self.body_deferred = later;
        self.body_deferred.sort_unstable();
        self.arm_offscreen_prefetch();
        self.body_paint = Some(next);
        Ok(())
    }

    fn shown_body_paint(&self) -> BodyPaint {
        let shown = self
            .body
            .as_ref()
            .expect("caller checked the edit session")
            .shown_layout();
        BodyPaint {
            geometry: shown.geometry.clone(),
            plan: shown.render_plan.clone(),
        }
    }

    fn pages_to_raster(&self, next: &BodyPaint) -> Vec<usize> {
        (0..next.geometry.pages.len())
            .filter(|&index| !self.keep_body_page(index, next))
            .collect()
    }

    fn keep_body_page(&self, index: usize, next: &BodyPaint) -> bool {
        if index >= self.pages.len()
            || self.pending_pages.contains(&index)
            || !self.pages[index].is_painted()
        {
            return false;
        }
        let Some((geometry, plan)) = self.painted_frame() else {
            return false;
        };
        layout_page_unchanged(geometry, plan, &next.geometry, &next.plan, index)
    }

    /// Bitmaps on screen before this sync. Lock pages until the first body paint.
    fn painted_frame(&self) -> Option<(&LayoutResult, &RenderPlan)> {
        if self.body_raster {
            let paint = self.body_paint.as_ref()?;
            return Some((&paint.geometry, &paint.plan));
        }
        let lock = self.app.as_ref()?.doc().lock()?;
        Some((&lock.geometry, &lock.render_plan))
    }

    fn paint_body_indices(
        &self,
        next: &BodyPaint,
        dirty: &[usize],
    ) -> Result<Vec<(usize, Raster)>, String> {
        if dirty.is_empty() {
            return Ok(Vec::new());
        }
        let body = self
            .body
            .as_ref()
            .ok_or_else(|| "no edit session".to_string())?;
        let faces = k2f_paint::load_faces(body.fonts()).map_err(|err| err.to_string())?;
        let images = &body.package().assets;
        let mut painted = Vec::with_capacity(dirty.len());
        for &page in dirty {
            let (width, height, rgba) = k2f_paint::rasterize_layout_page_rgba(
                &next.geometry,
                &next.plan,
                page,
                OFFICIAL_PNG_SCALE,
                &faces,
                images,
            )
            .map_err(|err| err.to_string())?;
            painted.push((page, Raster::from_rgba_bytes(width, height, &rgba)));
        }
        Ok(painted)
    }

    /// One page of the layout the last sync stored. Faces are parsed for this page.
    pub(super) fn raster_stored_page(&self, page: usize) -> Result<Raster, String> {
        let paint = self
            .body_paint
            .as_ref()
            .ok_or_else(|| "no body paint".to_string())?;
        let body = self
            .body
            .as_ref()
            .ok_or_else(|| "no edit session".to_string())?;
        let faces = k2f_paint::load_faces(body.fonts()).map_err(|err| err.to_string())?;
        let (width, height, rgba) = k2f_paint::rasterize_layout_page_rgba(
            &paint.geometry,
            &paint.plan,
            page,
            OFFICIAL_PNG_SCALE,
            &faces,
            &body.package().assets,
        )
        .map_err(|err| err.to_string())?;
        Ok(Raster::from_rgba_bytes(width, height, &rgba))
    }

    fn install_body_pages(
        &mut self,
        next: &BodyPaint,
        painted: Vec<(usize, Raster)>,
        deferred: &[usize],
    ) {
        let count = next.geometry.pages.len();
        self.pages.truncate(count);
        while self.pages.len() < count {
            let index = self.pages.len();
            let (width, height) = page_px(&next.geometry.pages[index]);
            self.pages.push(PageSlot::unpainted(width, height));
        }
        for &index in deferred {
            let (width, height) = page_px(&next.geometry.pages[index]);
            self.pages[index].make_unpainted(width, height);
        }
        for (index, raster) in painted {
            self.pages[index].replace_baseline(raster);
        }
        debug_assert_eq!(self.pages.len(), count);
    }
}
