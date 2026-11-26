//! winit + softbuffer lock viewer. Pixels come from `render_page` at
//! `OFFICIAL_PNG_SCALE`; zoom is blit-time UI scale of that bitmap.
//! Chrome text uses Roboto → NotoSansSC → OS UI faces (chrome only).

mod blit;
mod chrome;
mod commands;
mod coords;
mod discard_dialog;
pub mod display_scale;
mod draw;
mod edit;
mod empty;
mod event_loop;
mod font;
mod form_fill;
mod form_overlay;
mod hud;
mod input;
#[cfg(target_os = "macos")]
mod macos;
mod open_path;
mod page_slot;
mod pdf_dialog;
mod persist;
mod popover;
mod raster;
mod reload;
mod scroll;
mod session;
mod stack;
mod wake;
mod watch;
mod zoom;

pub use crate::export::{
    default_export_path, default_pdf_path, ensure_extension, ensure_pdf_path, export_file_name,
    pdf_file_name, pick_save_path, ExportFormat,
};
pub use chrome::{banner_copy, overlay_label, page_inset_y, window_chrome_h, window_title};
pub use coords::PageView;
pub use commands::{Command, MenuTab};
pub use hud::{
    copy_hit, export_hit, export_label_x, export_menu_hit, export_menu_item_hit, open_hit,
    reload_hit, ChromeHit, COPY_ALL_TOOLTIP, EXPORT_ACTION_LABEL, HUD_HEIGHT, STATUS_HEIGHT,
};
pub use input::{accept_key, key_action, next_zoom_step, Action, KeyBind};
pub use open_path::path_from_open_string;
pub use raster::decode_png;
pub use scroll::{clamp_scroll, line_delta_px, wheel_y_to_scroll, LINE_PX};
pub use session::{PointerCursor, Session};
pub use stack::{content_height, content_viewport_w, page_at_scroll, page_tops, PAGE_GAP};
pub use zoom::{
    content_y_from_anchor, content_y_under, scroll_to_keep_anchor, stack_anchor,
    zoom_after_ctrl_wheel, zoom_after_pinch,
};

use crate::AppState;
use std::path::PathBuf;

/// Open a native window and run until the user closes it.
pub fn run(app: Option<AppState>, source: Option<PathBuf>) -> anyhow::Result<()> {
    event_loop::run(app, source)
}
