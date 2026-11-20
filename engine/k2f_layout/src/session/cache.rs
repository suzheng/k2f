//! Session cache of `layout_text` / `layout_code_block` results.
//!
//! The key is the node's text (its content revision), role, variant,
//! modifiers, wrap width, and font-byte identity. Theme values are not in
//! the key: one [`LayoutMemory`](super::LayoutMemory) belongs to one theme.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use k2f_core::Modifier;
use k2f_text::FontLibrary;

use super::flow_log::FlowLog;
use crate::text_layout::TextLayout;
use crate::LayoutContext;

#[derive(Clone, PartialEq, Eq, Hash)]
struct ModifierKey {
    start: usize,
    end: usize,
    kind: String,
    intent: String,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MeasureKey {
    text: String,
    role: String,
    variant: Option<String>,
    modifiers: Vec<ModifierKey>,
    /// `None` for preformatted code, which does not wrap on width.
    width: Option<i128>,
    font_identity: u64,
}

impl MeasureKey {
    fn new(
        text: &str,
        role: &str,
        variant: Option<&str>,
        modifiers: &[Modifier],
        width: Option<i128>,
        font_identity: u64,
    ) -> Self {
        Self {
            text: text.to_string(),
            role: role.to_string(),
            variant: variant.map(str::to_string),
            modifiers: modifiers
                .iter()
                .map(|m| ModifierKey {
                    start: m.range[0],
                    end: m.range[1],
                    kind: m.mod_type.clone(),
                    intent: m.intent.clone(),
                })
                .collect(),
            width,
            font_identity,
        }
    }
}

#[derive(Default)]
struct TextStore {
    map: HashMap<MeasureKey, TextLayout>,
    hits: u64,
    misses: u64,
}

impl TextStore {
    fn get(&mut self, key: &MeasureKey) -> Option<TextLayout> {
        let hit = self.map.get(key)?.clone();
        self.hits += 1;
        Some(hit)
    }

    fn insert(&mut self, key: MeasureKey, layout: TextLayout) {
        if self.map.insert(key, layout).is_none() {
            self.misses += 1;
        }
    }

    fn clear(&mut self) {
        self.map.clear();
    }
}

pub(crate) struct Pass {
    pub dirty: Option<HashSet<String>>,
    pub commit: bool,
    pub previous: Option<FlowLog>,
    pub new_log: Option<FlowLog>,
    pub recomputed: usize,
}

pub(crate) struct MemoryInner {
    text: TextStore,
    pub flow: Option<FlowLog>,
    pub pass: Option<Pass>,
    pub depth: u32,
    font_identity: u64,
    fonts_ptr: Option<usize>,
    last_recomputed: usize,
}

impl Default for MemoryInner {
    fn default() -> Self {
        Self {
            text: TextStore::default(),
            flow: None,
            pass: None,
            depth: 0,
            font_identity: 0,
            fonts_ptr: None,
            last_recomputed: 0,
        }
    }
}

impl MemoryInner {
    fn bind_fonts(&mut self, fonts: &FontLibrary) {
        let ptr = fonts as *const FontLibrary as usize;
        if self.fonts_ptr == Some(ptr) {
            return;
        }
        let id = hash_fonts(fonts);
        if self.fonts_ptr.is_some() && id != self.font_identity {
            self.text.clear();
            self.flow = None;
        }
        self.fonts_ptr = Some(ptr);
        self.font_identity = id;
    }
}

/// Reusable text measurements and pagination checkpoints for one edit session.
#[derive(Clone)]
pub struct LayoutMemory {
    inner: Rc<RefCell<MemoryInner>>,
}

impl LayoutMemory {
    pub fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(MemoryInner::default())),
        }
    }

    pub fn text_hits(&self) -> u64 {
        self.inner.borrow().text.hits
    }

    pub fn text_misses(&self) -> u64 {
        self.inner.borrow().text.misses
    }

    /// Stored `layout_text` / `layout_code_block` results. Zero after a fresh memory.
    pub fn text_entry_count(&self) -> usize {
        self.inner.borrow().text.map.len()
    }

    /// A committed pagination checkpoint the next key could resume.
    pub fn has_flow_checkpoint(&self) -> bool {
        self.inner.borrow().flow.is_some()
    }

    /// Top-level flow items placed by the last committed pagination.
    pub fn items_recomputed(&self) -> usize {
        self.inner.borrow().last_recomputed
    }

    /// Drop pagination checkpoints. Text measurements stay.
    ///
    /// Used when a form value changes: the field box does not move, and the
    /// next layout must not reuse glyphs shaped for the previous value.
    pub fn discard_flow(&self) {
        self.inner.borrow_mut().flow = None;
    }

    pub(crate) fn begin(&self, fonts: &FontLibrary, dirty: Option<&[String]>, commit: bool) {
        let mut guard = self.inner.borrow_mut();
        guard.bind_fonts(fonts);
        let previous = guard.flow.take();
        guard.pass = Some(Pass {
            dirty: dirty.map(|ids| ids.iter().cloned().collect()),
            commit,
            previous,
            new_log: None,
            recomputed: 0,
        });
    }

    pub(crate) fn finish(&self, ok: bool) {
        let mut guard = self.inner.borrow_mut();
        let Some(pass) = guard.pass.take() else {
            return;
        };
        if ok && pass.commit {
            if let Some(log) = pass.new_log {
                guard.flow = Some(log);
                guard.last_recomputed = pass.recomputed;
                return;
            }
        }
        guard.flow = pass.previous;
    }

    pub(crate) fn handle(&self) -> Rc<RefCell<MemoryInner>> {
        Rc::clone(&self.inner)
    }
}

pub(crate) fn memory_is_outer(ctx: &LayoutContext) -> bool {
    ctx.memory.as_ref().is_some_and(|memory| {
        let guard = memory.borrow();
        guard.depth == 0 && guard.pass.is_some()
    })
}

/// Return a cached [`TextLayout`] or store the one `compute` builds.
pub(crate) fn remember(
    ctx: &LayoutContext,
    text: &str,
    role: &str,
    variant: Option<&str>,
    modifiers: &[Modifier],
    width: Option<i128>,
    compute: impl FnOnce() -> Result<TextLayout, String>,
) -> Result<TextLayout, String> {
    let Some(memory) = ctx.memory.clone() else {
        return compute();
    };
    let font_identity = memory.borrow().font_identity;
    let key = MeasureKey::new(text, role, variant, modifiers, width, font_identity);
    if let Some(hit) = memory.borrow_mut().text.get(&key) {
        return Ok(hit);
    }
    let layout = compute()?;
    memory.borrow_mut().text.insert(key, layout.clone());
    Ok(layout)
}

fn hash_fonts(fonts: &FontLibrary) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    fonts.path_order().hash(&mut hasher);
    let mut names: Vec<&String> = fonts.names().collect();
    names.sort();
    for name in names {
        name.hash(&mut hasher);
        if let Some(font) = fonts.get_font(name) {
            font.data.hash(&mut hasher);
        }
    }
    hasher.finish()
}
