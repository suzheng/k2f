//! macOS File/Settings menus and Finder open-document events.
//! Does not replace winit's NSApplicationDelegate (that panics on 0.30).

use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;

use winit::event_loop::EventLoopProxy;

use super::wake::Wake;
use crate::copy::CopyFormat;

mod menu;
mod open_docs;

pub use menu::{install_menus, sync_copy_format_menu};

static PROXY: Mutex<Option<EventLoopProxy<Wake>>> = Mutex::new(None);
static OPEN_PATHS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static MENU_OPEN: Mutex<bool> = Mutex::new(false);
static PENDING_COPY_FORMAT: Mutex<Option<CopyFormat>> = Mutex::new(None);
static PENDING_COMMAND: AtomicI32 = AtomicI32::new(-1);

pub fn install(proxy: EventLoopProxy<Wake>) {
    *PROXY.lock().expect("open proxy") = Some(proxy);
    open_docs::install();
}

pub fn take_open_paths() -> Vec<PathBuf> {
    std::mem::take(&mut *OPEN_PATHS.lock().expect("open paths"))
}

pub fn take_menu_open() -> bool {
    let mut flag = MENU_OPEN.lock().expect("menu open");
    let was = *flag;
    *flag = false;
    was
}

pub fn take_copy_format() -> Option<CopyFormat> {
    PENDING_COPY_FORMAT.lock().expect("copy format").take()
}

pub fn take_command() -> Option<i32> {
    let tag = PENDING_COMMAND.swap(-1, Ordering::SeqCst);
    (tag >= 0).then_some(tag)
}

fn wake() {
    if let Some(proxy) = PROXY.lock().expect("open proxy").as_ref() {
        let _ = proxy.send_event(Wake::Os);
    }
}

fn push_paths(paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    OPEN_PATHS.lock().expect("open paths").extend(paths);
    wake();
}

fn request_menu_open() {
    *MENU_OPEN.lock().expect("menu open") = true;
    wake();
}

fn request_command(tag: i32) {
    PENDING_COMMAND.store(tag, Ordering::SeqCst);
    wake();
}

fn request_copy_format(format: CopyFormat) {
    *PENDING_COPY_FORMAT.lock().expect("copy format") = Some(format);
    wake();
}
