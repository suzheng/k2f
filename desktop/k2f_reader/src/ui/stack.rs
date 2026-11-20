//! Word-style vertical stack of lock pages.

use super::coords::{scaled_png_size, PageView};

/// Gutter between sheets, matching `.k2f-stack { gap: 24px }`.
pub const PAGE_GAP: f64 = 24.0;

/// Last page whose top is at or above viewportTop + 25% of viewport height.
pub fn page_at_scroll(scroll_top: f64, viewport_height: f64, page_tops: &[f64]) -> usize {
    if page_tops.is_empty() {
        return 0;
    }
    let probe = scroll_top + viewport_height * 0.25;
    for i in (0..page_tops.len()).rev() {
        if page_tops[i] <= probe {
            return i;
        }
    }
    0
}

pub fn page_tops(heights: &[u32]) -> Vec<f64> {
    let mut tops = Vec::with_capacity(heights.len());
    let mut y = 0.0;
    for (i, &h) in heights.iter().enumerate() {
        tops.push(y);
        y += f64::from(h);
        if i + 1 < heights.len() {
            y += PAGE_GAP;
        }
    }
    tops
}

pub fn content_height(heights: &[u32]) -> f64 {
    if heights.is_empty() {
        return 0.0;
    }
    heights.iter().map(|&h| f64::from(h)).sum::<f64>()
        + PAGE_GAP * heights.len().saturating_sub(1) as f64
}

pub fn origin_y(page: usize, tops: &[f64], scroll_y: f64, inset_y: f64) -> f64 {
    inset_y + tops.get(page).copied().unwrap_or(0.0) - scroll_y
}

/// Width of the page stage. The vertical scrollbar stays on the right.
pub fn content_viewport_w(win_w: u32) -> u32 {
    win_w.saturating_sub(super::hud::SCROLLBAR_WIDTH)
}

/// Window X of a sheet inside the content column.
///
/// `content_w` is the widest scaled page. A narrower sheet stays centered in
/// that column. When the column fits the viewport, it is centered and
/// `scroll_x` is unused. When it does not, `scroll_x == 0` shows the left
/// edge and the clamp maximum shows the right edge.
pub fn origin_x(viewport_w: u32, page_w: u32, content_w: u32, scroll_x: f64) -> f64 {
    let vw = f64::from(viewport_w);
    let pw = f64::from(page_w);
    let cw = f64::from(content_w).max(pw);
    let column_x = if cw <= vw {
        (vw - cw) * 0.5
    } else {
        -scroll_x
    };
    column_x + (cw - pw) * 0.5
}

pub fn page_view(
    win_w: u32,
    png_w: u32,
    png_h: u32,
    zoom: f32,
    origin_y: f64,
    content_w: u32,
    scroll_x: f64,
) -> PageView {
    let (sw, _) = scaled_png_size(png_w, png_h, zoom);
    PageView {
        origin_x: origin_x(content_viewport_w(win_w), sw, content_w, scroll_x),
        origin_y,
        zoom,
        png_w,
        png_h,
    }
}

pub fn hit_index(x: f64, y: f64, views: &[PageView]) -> Option<usize> {
    views.iter().position(|v| {
        let (sw, sh) = v.scaled_size();
        x >= v.origin_x
            && x < v.origin_x + f64::from(sw)
            && y >= v.origin_y
            && y < v.origin_y + f64::from(sh)
    })
}
