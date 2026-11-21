//! In-place caret, typing, and save. The node popover stays a separate path.

use super::super::blit::blend_rect;
use super::super::draw::{fill_rect, Rect};
use super::super::page_slot::PageSlot;
use super::super::raster::{decode_png, Raster};
use super::super::stack::hit_index;
use super::Session;
use crate::copy::{CopyPayload, SelectedNode};
use anyhow::Context;
use k2f_core::{collect_boxes, find_in_trees, hit_layout, NodeContent, Pt};
use k2f_edit::{caret_in_boxes, Caret, NO_NODE_POSITION};

use super::click_miss::{tex_status, ClickMiss};
use k2f_paint::OFFICIAL_PNG_SCALE;
use std::path::Path;

const CARET_INK: u32 = 0xFF1A1A1A;
const PREEDIT_INK: u32 = 0xFF1A66CC;

impl Session {
    pub(super) fn open_body(&mut self) -> anyhow::Result<()> {
        let package = self
            .app
            .as_ref()
            .context("no document")?
            .doc()
            .package()
            .clone();
        let session =
            k2f_edit::EditSession::open(package).map_err(|err| anyhow::anyhow!("{err}"))?;
        self.body = Some(session);
        self.clear_geometry_wait();
        Ok(())
    }

    pub fn body_dirty(&self) -> bool {
        self.body.as_ref().is_some_and(|body| body.is_dirty())
    }

    /// Form values or in-place text should block a disk reload.
    pub fn blocks_reload(&self) -> bool {
        self.is_fill_dirty() || self.body_dirty()
    }

    pub(super) fn show_save_button(&self) -> bool {
        if !self.is_editing() {
            return false;
        }
        self.app.as_ref().is_some_and(|app| app.has_form_fields()) || self.body_dirty()
    }

    pub fn body_keys(&self) -> bool {
        self.is_editing()
            && !self.popover_open()
            && self.fill.active().is_none()
            && self
                .body
                .as_ref()
                .is_some_and(|body| body.caret().is_some())
    }

    pub fn body_caret(&self) -> Option<(String, usize)> {
        let caret = self.body.as_ref()?.caret()?;
        Some((caret.node_id.clone(), caret.char_index.0))
    }

    pub fn body_text(&self, id: &str) -> Option<String> {
        self.body.as_ref()?.node_text(id).map(str::to_string)
    }

    pub fn body_root_json(&self) -> Option<String> {
        let root = &self.body.as_ref()?.package().root;
        serde_json::to_string(root).ok()
    }

    pub fn relayout_count(&self) -> u64 {
        self.body
            .as_ref()
            .map(|body| body.relayout_count())
            .unwrap_or(0)
    }

    pub fn measure_stats(&self) -> (u64, u64) {
        self.body
            .as_ref()
            .map(|body| body.measure_stats())
            .unwrap_or((0, 0))
    }

    pub fn body_page_count(&self) -> Option<usize> {
        Some(self.body.as_ref()?.shown_layout().geometry.pages.len())
    }

    pub fn body_matches_compile(&self) -> anyhow::Result<bool> {
        self.body
            .as_ref()
            .context("no edit session")?
            .matches_compile()
            .map_err(|err| anyhow::anyhow!("{err}"))
    }

    /// Window point on a glyph half. `right` is the half at or past the advance midpoint.
    pub fn glyph_click_point(
        &mut self,
        id: &str,
        cluster: usize,
        right: bool,
    ) -> Option<(f64, f64)> {
        let (page, x_pt, y_pt) = {
            let body = self.body.as_ref()?;
            let geometry = &body.shown_layout().geometry;
            let (page, node, glyph) =
                geometry.pages.iter().enumerate().find_map(|(page, pg)| {
                    let mut nodes = Vec::new();
                    collect_boxes(&pg.root, id, &mut nodes);
                    nodes.into_iter().find_map(|node| {
                        node.glyphs
                            .iter()
                            .find(|glyph| {
                                glyph.cluster as usize == cluster && glyph.x_advance.0 > 0
                            })
                            .map(|glyph| (page, node, glyph))
                    })
                })?;
            let left = node.x.0 + glyph.x_offset.0;
            let adv = glyph.x_advance.0;
            let x = if right {
                left + adv * 3 / 4
            } else {
                left + adv / 4
            };
            let y = node.y.0 + glyph.y_offset.0 + 1;
            (page, x as f64 / 1000.0, y as f64 / 1000.0)
        };
        self.jump_to_page(page);
        let view = self.view_at(page, self.win_w, self.win_h);
        Some(view.pt_to_window(x_pt, y_pt))
    }

    /// Window point at the center of `id`. Empty cells have no glyph to aim at.
    pub fn box_click_point(&mut self, id: &str) -> Option<(f64, f64)> {
        let (page, x_pt, y_pt) = {
            let body = self.body.as_ref()?;
            let geometry = &body.shown_layout().geometry;
            let (page, node) = geometry.pages.iter().enumerate().find_map(|(page, pg)| {
                let mut nodes = Vec::new();
                collect_boxes(&pg.root, id, &mut nodes);
                nodes.into_iter().next().map(|node| (page, node))
            })?;
            if node.width.0 <= 0 || node.height.0 <= 0 {
                return None;
            }
            let x = node.x.0 + node.width.0 / 2;
            let y = node.y.0 + node.height.0 / 2;
            (page, x as f64 / 1000.0, y as f64 / 1000.0)
        };
        self.jump_to_page(page);
        let view = self.view_at(page, self.win_w, self.win_h);
        Some(view.pt_to_window(x_pt, y_pt))
    }

    /// Open the node popover. A text click no longer does this.
    pub fn open_node_popover_at(&mut self, x: f64, y: f64) {
        if !self.is_editing() {
            return;
        }
        let views = self.all_views(self.win_w, self.win_h);
        let Some(page) = hit_index(x, y, &views) else {
            return;
        };
        self.clear_body_caret();
        self.open_node_at(page, x, y);
    }

    pub fn press_enter(&mut self) {
        if self.popover_open() || self.fill.active().is_some() {
            self.fill_newline();
            return;
        }
        if !self.body_keys() {
            return;
        }
        let result = self.body.as_mut().map(|body| body.enter());
        match result {
            Some(Ok(_)) => {
                self.edit.clear_error();
                self.sync_body(true);
            }
            Some(Err(err)) => self.edit.set_error(err.to_string()),
            None => {}
        }
    }

    pub fn backspace_key(&mut self) {
        if self.popover_open() || self.fill.active().is_some() {
            self.fill_backspace();
            return;
        }
        if !self.body_keys() {
            return;
        }
        let result = self.body.as_mut().map(|body| body.backspace());
        match result {
            Some(Ok(_)) => {
                self.edit.clear_error();
                self.sync_body(false);
            }
            Some(Err(err)) => self.edit.set_error(err.to_string()),
            None => {}
        }
    }

    pub fn delete_key(&mut self) {
        if !self.body_keys() {
            return;
        }
        let result = self.body.as_mut().map(|body| body.delete_forward());
        match result {
            Some(Ok(_)) => {
                self.edit.clear_error();
                self.sync_body_pages();
            }
            Some(Err(err)) => self.edit.set_error(err.to_string()),
            None => {}
        }
    }

    pub fn move_body(&mut self, backward: bool, extend: bool) {
        if !self.body_keys() {
            return;
        }
        self.shift_body(|body| body.move_grapheme(backward, extend));
    }

    pub fn move_body_edge(&mut self, to_end: bool, extend: bool) {
        if !self.body_keys() {
            return;
        }
        self.shift_body(|body| body.move_line_edge(to_end, extend));
    }

    fn shift_body(&mut self, step: impl FnOnce(&mut k2f_edit::EditSession)) {
        let pending = self
            .body
            .as_ref()
            .is_some_and(|body| !body.preedit().is_empty());
        if let Some(body) = self.body.as_mut() {
            step(body);
        }
        if pending {
            self.sync_body_pages();
        }
    }

    pub fn set_preedit(&mut self, text: &str) {
        self.fill_set_preedit(text.to_string());
    }

    pub fn commit_ime(&mut self, text: &str) {
        self.fill_commit_ime(text.to_string());
    }

    pub fn save_body(&mut self) -> anyhow::Result<Vec<u8>> {
        let bytes = self.compiled_body()?;
        self.finish_package(bytes)
    }

    /// Compile the open package and write `path`. The previous source file is left as it was.
    pub fn save_body_as(&mut self, path: &Path) -> anyhow::Result<Vec<u8>> {
        let bytes = self.compiled_body()?;
        super::super::persist::replace_file(path, &bytes)
            .with_context(|| format!("write {}", path.display()))?;
        self.load(&bytes)?;
        self.source_path = Some(path.to_path_buf());
        self.staged_save = Some(super::StagedSave::Written);
        Ok(bytes)
    }

    fn compiled_body(&mut self) -> anyhow::Result<Vec<u8>> {
        self.fill.commit_active();
        if self.fill.is_dirty() {
            let dirty = self.fill.dirty().clone();
            let body = self.body.as_mut().context("no edit session")?;
            for (id, value) in &dirty {
                body.write_node_text(id, value)
                    .map_err(|err| anyhow::anyhow!("{err}"))?;
            }
        }
        let body = self.body.as_mut().context("no edit session")?;
        body.publish().map_err(|err| anyhow::anyhow!("{err}"))
    }

    pub(crate) fn clear_body_caret(&mut self) {
        self.body_press = None;
        if let Some(body) = self.body.as_mut() {
            body.clear_caret();
        }
    }

    pub(super) fn press_body_caret(&mut self, x: f64, y: f64) -> bool {
        if self
            .body
            .as_ref()
            .is_some_and(|body| !body.preedit().is_empty())
        {
            self.cancel_body_preedit();
        }
        let caret = match self.hit_body_caret(x, y) {
            Ok(caret) => caret,
            Err(ClickMiss::MathSource { id, page }) if self.is_editing() => {
                self.body_press = None;
                self.drag_from = None;
                self.drag_to = None;
                self.drag_page = None;
                self.open_math_source(&id, page);
                return true;
            }
            Err(miss) => {
                if self.is_editing() {
                    self.edit.set_error(miss.status());
                    // Keep this sentence. Falling through opens the old dialog,
                    // which replaces it with the generic in-place message.
                    self.body_press = None;
                    self.drag_from = None;
                    self.drag_to = None;
                    self.drag_page = None;
                    return true;
                }
                return false;
            }
        };
        self.edit.clear_error();
        if let Some(body) = self.body.as_mut() {
            body.place_caret(caret.clone(), false);
        }
        self.body_press = Some(caret);
        self.drag_from = Some((x, y));
        self.drag_to = Some((x, y));
        self.drag_page = None;
        self.sel_from = None;
        self.sel_to = None;
        self.selection_page = None;
        true
    }

    pub(super) fn extend_body_drag(&mut self, x: f64, y: f64) {
        let Some(anchor) = self.body_press.clone() else {
            return;
        };
        let Ok(hit) = self.hit_body_caret(x, y) else {
            return;
        };
        let _ = anchor;
        if let Some(body) = self.body.as_mut() {
            body.place_caret(hit, true);
        }
    }

    pub(super) fn finish_body_pointer(&mut self, x: f64, y: f64) {
        let from = self.drag_from.take();
        self.drag_to = None;
        self.body_press = None;
        let Some(from) = from else {
            return;
        };
        if !super::click_not_drag(from, (x, y)) {
            return;
        }
        if let Ok(hit) = self.hit_body_caret(x, y) {
            if let Some(body) = self.body.as_mut() {
                body.place_caret(hit, false);
            }
        }
    }

    pub(super) fn insert_body_text(&mut self, text: &str) {
        let result = self.body.as_mut().map(|body| body.insert_text(text));
        match result {
            Some(Ok(_)) => {
                self.edit.clear_error();
                self.sync_body_pages();
            }
            Some(Err(err)) => self.edit.set_error(err.to_string()),
            None => {}
        }
    }

    pub(super) fn set_body_preedit(&mut self, text: String) {
        let result = self.body.as_mut().map(|body| body.set_preedit(&text));
        if let Some(Err(err)) = result {
            self.edit.set_error(err.to_string());
            return;
        }
        self.sync_body_pages();
    }

    pub(super) fn commit_body_ime(&mut self, text: String) {
        let result = self.body.as_mut().map(|body| body.commit_ime_text(&text));
        if let Some(Err(err)) = result {
            self.edit.set_error(err.to_string());
            return;
        }
        self.sync_body_pages();
    }

    pub(super) fn cancel_body_preedit(&mut self) {
        let pending = self
            .body
            .as_ref()
            .is_some_and(|body| !body.preedit().is_empty());
        if let Some(body) = self.body.as_mut() {
            body.cancel_preedit();
        }
        if pending {
            self.sync_body_pages();
        }
    }

    pub(super) fn body_ime_area(&self) -> Option<(f64, f64, f64, f64)> {
        if !self.body_keys() {
            return None;
        }
        let mark = self.body.as_ref()?.caret_mark()?;
        let (x0, y0, _, y1) = self.mark_window(
            self.win_w,
            self.win_h,
            mark.page,
            mark.x,
            mark.y,
            Pt(0),
            mark.height,
        )?;
        Some((x0, y0, 2.0, (y1 - y0).max(1.0)))
    }

    pub(super) fn body_copy(&self) -> Option<CopyPayload> {
        let body = self.body.as_ref()?;
        let spans = body.selected_spans();
        if spans.is_empty() {
            return None;
        }
        let mut nodes = Vec::with_capacity(spans.len());
        for span in spans {
            let text = body.shown_text(&span.node_id)?;
            let start = k2f_core::byte_at_char(&text, span.start)?.0;
            let end = k2f_core::byte_at_char(&text, span.end)?.0;
            nodes.push(SelectedNode {
                node_id: span.node_id,
                char_start: span.start.0,
                char_end: span.end.0,
                text: text[start..end].to_string(),
            });
        }
        let plain = nodes
            .iter()
            .map(|node| node.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if plain.is_empty() {
            return None;
        }
        Some(CopyPayload { plain, nodes })
    }

    pub(super) fn body_page_png(&self, page: usize, scale: f32) -> Option<Vec<u8>> {
        let body = self.body.as_ref()?;
        let shown = body.shown_layout();
        k2f_paint::render_layout_page_to_png(
            &shown.geometry,
            &shown.render_plan,
            page,
            scale,
            body.fonts(),
            &body.package().assets,
        )
        .ok()
    }

    pub(super) fn paint_body_chrome(&self, buf: &mut [u32], win_w: u32, win_h: u32) {
        if !self.is_editing() || self.popover_open() {
            return;
        }
        let (selections, underlines, mark) = {
            let Some(body) = self.body.as_ref() else {
                return;
            };
            if body.caret().is_none() && body.preedit().is_empty() {
                return;
            }
            (
                body.selection_boxes(),
                body.preedit_boxes(),
                body.caret_mark(),
            )
        };
        for glyph in selections {
            if let Some((x0, y0, x1, y1)) = self.mark_window(
                win_w,
                win_h,
                glyph.page,
                glyph.x,
                glyph.y,
                glyph.width,
                glyph.height,
            ) {
                blend_rect(buf, win_w, win_h, x0, y0, x1, y1);
            }
        }
        for glyph in underlines {
            if let Some((x0, _y0, x1, y1)) = self.mark_window(
                win_w,
                win_h,
                glyph.page,
                glyph.x,
                glyph.y,
                glyph.width,
                glyph.height,
            ) {
                let top = y1 - 2.0;
                fill_rect(
                    buf,
                    win_w,
                    win_h,
                    Rect::new(
                        x0.round() as i32,
                        top.round() as i32,
                        (x1 - x0).max(1.0) as u32,
                        2,
                    ),
                    PREEDIT_INK,
                );
            }
        }
        if let Some(mark) = mark {
            if let Some((x0, y0, _, y1)) =
                self.mark_window(win_w, win_h, mark.page, mark.x, mark.y, Pt(0), mark.height)
            {
                let h = (y1 - y0).max(1.0) as u32;
                fill_rect(
                    buf,
                    win_w,
                    win_h,
                    Rect::new(x0.round() as i32, y0.round() as i32, 2, h),
                    CARET_INK,
                );
            }
        }
    }

    fn hit_body_caret(&self, x: f64, y: f64) -> Result<Caret, ClickMiss> {
        if !self.is_editing() {
            return Err(ClickMiss::Outside);
        }
        let body = self.body.as_ref().ok_or(ClickMiss::Outside)?;
        let views = self.all_views(self.win_w, self.win_h);
        let page = hit_index(x, y, &views).ok_or(ClickMiss::Outside)?;
        let (px, py) = views[page].window_to_pt(x, y);
        let at_x = Pt(super::milli_pt(px) as i128);
        let at_y = Pt(super::milli_pt(py) as i128);
        let geometry = &body.shown_layout().geometry;
        let hit = hit_layout(geometry, page, at_x, at_y).ok_or(ClickMiss::Outside)?;
        let id = hit.leaf().ok_or(ClickMiss::Outside)?.to_string();
        let page_root = &geometry.pages.get(page).ok_or(ClickMiss::Outside)?.root;
        let root = &body.package().root;
        let running = &body.package().manifest.running_blocks;
        if find_in_trees(root, running, &id)
            .is_some_and(|node| matches!(node.content, NodeContent::Math(_)))
        {
            return Err(ClickMiss::MathSource { id, page });
        }
        let text_node = find_in_trees(root, running, &id).is_some_and(|node| {
            matches!(
                node.content,
                NodeContent::Text(_) | NodeContent::CodeBlock(_)
            )
        });
        if text_node {
            let text = body.shown_text(&id).unwrap_or_default();
            let mut nodes = Vec::new();
            collect_boxes(page_root, &id, &mut nodes);
            if let Some(caret) = caret_in_boxes(&nodes, &text, at_x, at_y) {
                return Ok(caret);
            }
            return Err(ClickMiss::Explained(format!(
                "Clicked '{id}' on a mark that is not part of the text. {NO_NODE_POSITION}"
            )));
        }
        Err(super::click_miss::explain(root, running, &hit.ids))
    }

    fn open_math_source(&mut self, id: &str, page: usize) {
        self.clear_body_caret();
        let node = self.body.as_ref().and_then(|body| {
            find_in_trees(
                &body.package().root,
                &body.package().manifest.running_blocks,
                id,
            )
            .cloned()
        });
        let Some(node) = node else {
            self.edit.set_error(format!(
                "Clicked formula '{id}', which is not in the document."
            ));
            return;
        };
        let Some(sel) = k2f_core::selection_of(&node) else {
            self.edit
                .set_error(format!("Clicked formula '{id}', which has no TeX source."));
            return;
        };
        self.edit.show_math(&sel, page);
        self.edit.set_error(tex_status(id));
    }

    pub(super) fn sync_body_pages(&mut self) {
        self.sync_body(false);
    }

    pub(crate) fn sync_body(&mut self, force: bool) {
        let show = force
            || self.body_dirty()
            || self
                .body
                .as_ref()
                .is_some_and(|body| !body.preedit().is_empty());
        if !show {
            if self.body_raster {
                if self.reload_pages().is_ok() {
                    self.body_raster = false;
                }
            }
            return;
        }
        let scale = OFFICIAL_PNG_SCALE;
        let mut pngs = Vec::new();
        let mut failed = None;
        if let Some(body) = self.body.as_ref() {
            let shown = body.shown_layout();
            pngs.reserve(shown.geometry.pages.len());
            for page in 0..shown.geometry.pages.len() {
                match k2f_paint::render_layout_page_to_png(
                    &shown.geometry,
                    &shown.render_plan,
                    page,
                    scale,
                    body.fonts(),
                    &body.package().assets,
                ) {
                    Ok(png) => pngs.push(png),
                    Err(err) => {
                        failed = Some(err.to_string());
                        break;
                    }
                }
            }
        }
        if let Some(err) = failed {
            self.edit.set_error(err);
            return;
        }
        let mut pages = Vec::with_capacity(pngs.len());
        for png in pngs {
            let Ok(img) = decode_png(&png) else {
                return;
            };
            pages.push(PageSlot::from_baseline(Raster::from_rgba(&img)));
        }
        self.pages = pages;
        self.body_raster = true;
        self.zoom_changed_at = None;
        self.clamp_scroll();
    }

    /// Page millipts in the frame that placed the page. `scaled_size` drops the left letterbox.
    fn mark_window(
        &self,
        win_w: u32,
        win_h: u32,
        page: usize,
        x: Pt,
        y: Pt,
        w: Pt,
        h: Pt,
    ) -> Option<(f64, f64, f64, f64)> {
        let view = self.view_at(page, win_w, win_h);
        let (x0, y0) = view.pt_to_window(x.as_f64_pt(), y.as_f64_pt());
        let (x1, y1) = view.pt_to_window((x.0 + w.0) as f64 / 1000.0, (y.0 + h.0) as f64 / 1000.0);
        Some((x0, y0, x1, y1))
    }
}
