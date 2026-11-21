//! Word-style menus. The toolbar is the testable surface; the macOS menu
//! calls the same [`Command`] values.

use super::draw::{fill_rect, fill_round_rect, Rect};
use super::font::{draw_text_centered, draw_text_px, text_width_px, BODY_PX};
use super::hud::{dip, ChromeHit};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuTab {
    File,
    Edit,
    Insert,
    Format,
    View,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    New,
    Save,
    SaveAs,
    ExportPdf,
    ExportPng,
    Undo,
    Redo,
    Cut,
    CopySel,
    Paste,
    SelectAll,
    Find,
    Paragraph,
    H1,
    H2,
    H3,
    H4,
    ListItem,
    Rule,
    Table,
    PageBreak,
    Emphasis,
    Underline,
    Strike,
    Link,
    Super,
    Sub,
    RoleBody,
    RoleH1,
    ZoomIn,
    ZoomOut,
    ToggleEdit,
    Page,
    MoveEarlier,
    MoveLater,
}

impl Command {
    pub fn tag(self) -> i32 {
        self as i32
    }

    pub fn from_tag(tag: i32) -> Option<Self> {
        ALL.get(tag as usize).copied()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Save => "Save",
            Self::SaveAs => "Save As",
            Self::ExportPdf => "Export PDF",
            Self::ExportPng => "Export PNG",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Cut => "Cut",
            Self::CopySel => "Copy",
            Self::Paste => "Paste",
            Self::SelectAll => "Select All",
            Self::Find => "Find",
            Self::Paragraph => "Paragraph",
            Self::H1 => "Heading 1",
            Self::H2 => "Heading 2",
            Self::H3 => "Heading 3",
            Self::H4 => "Heading 4",
            Self::ListItem => "List item",
            Self::Rule => "Rule",
            Self::Table => "Table 2×2",
            Self::PageBreak => "Page break",
            Self::Emphasis => "Emphasis",
            Self::Underline => "Underline",
            Self::Strike => "Strikethrough",
            Self::Link => "Link",
            Self::Super => "Superscript",
            Self::Sub => "Subscript",
            Self::RoleBody => "Role: body",
            Self::RoleH1 => "Role: heading",
            Self::ZoomIn => "Zoom in",
            Self::ZoomOut => "Zoom out",
            Self::ToggleEdit => "Done",
            Self::Page => "Page number",
            Self::MoveEarlier => "Move earlier",
            Self::MoveLater => "Move later",
        }
    }

    /// Theme role this command writes. `None` is always shown.
    pub fn needs_role(self) -> Option<&'static str> {
        match self {
            Self::Paragraph | Self::PageBreak | Self::RoleBody => Some("body"),
            Self::H1 | Self::RoleH1 => Some("h1"),
            Self::H2 => Some("h2"),
            Self::H3 => Some("h3"),
            Self::H4 => Some("h4"),
            Self::ListItem => Some("list_item"),
            Self::Rule => Some("rule"),
            Self::Table => Some("table"),
            _ => None,
        }
    }

    fn tab(self) -> MenuTab {
        match self {
            Self::New | Self::Save | Self::SaveAs | Self::ExportPdf | Self::ExportPng => {
                MenuTab::File
            }
            Self::Undo
            | Self::Redo
            | Self::Cut
            | Self::CopySel
            | Self::Paste
            | Self::SelectAll
            | Self::Find
            | Self::MoveEarlier
            | Self::MoveLater => MenuTab::Edit,
            Self::Paragraph
            | Self::H1
            | Self::H2
            | Self::H3
            | Self::H4
            | Self::ListItem
            | Self::Rule
            | Self::Table
            | Self::PageBreak => MenuTab::Insert,
            Self::Emphasis
            | Self::Underline
            | Self::Strike
            | Self::Link
            | Self::Super
            | Self::Sub
            | Self::RoleBody
            | Self::RoleH1 => MenuTab::Format,
            Self::ZoomIn | Self::ZoomOut | Self::ToggleEdit | Self::Page => MenuTab::View,
        }
    }
}

const ALL: &[Command] = &[
    Command::New,
    Command::Save,
    Command::SaveAs,
    Command::ExportPdf,
    Command::ExportPng,
    Command::Undo,
    Command::Redo,
    Command::Cut,
    Command::CopySel,
    Command::Paste,
    Command::SelectAll,
    Command::Find,
    Command::Paragraph,
    Command::H1,
    Command::H2,
    Command::H3,
    Command::H4,
    Command::ListItem,
    Command::Rule,
    Command::Table,
    Command::PageBreak,
    Command::Emphasis,
    Command::Underline,
    Command::Strike,
    Command::Link,
    Command::Super,
    Command::Sub,
    Command::RoleBody,
    Command::RoleH1,
    Command::ZoomIn,
    Command::ZoomOut,
    Command::ToggleEdit,
    Command::Page,
    Command::MoveEarlier,
    Command::MoveLater,
];

const TABS: &[(MenuTab, &str)] = &[
    (MenuTab::File, "File"),
    (MenuTab::Edit, "Edit"),
    (MenuTab::Insert, "Insert"),
    (MenuTab::Format, "Format"),
    (MenuTab::View, "View"),
];

pub struct WordChrome {
    pub tabs: Vec<(MenuTab, Rect)>,
    pub items: Vec<(Command, Rect)>,
    /// Theme roles under the format menu, and variants in the column beside it.
    pub picks: Vec<(ChromeHit, String, Rect)>,
}

pub fn layout(
    left: i32,
    btn_y: i32,
    btn_h: u32,
    max_x: i32,
    scale: f32,
    open: Option<MenuTab>,
    allow: impl Fn(Command) -> bool,
) -> WordChrome {
    let gap = dip(8, scale) as i32;
    let tab_w = dip(72, scale);
    let mut x = left;
    let mut tabs = Vec::new();
    for (tab, _) in TABS {
        if x + tab_w as i32 > max_x {
            break;
        }
        tabs.push((*tab, Rect::new(x, btn_y, tab_w, btn_h)));
        x += tab_w as i32 + gap;
    }
    let mut items = Vec::new();
    if let Some(tab) = open {
        if let Some((_, tab_rect)) = tabs.iter().find(|(id, _)| *id == tab) {
            let cmds: Vec<Command> = ALL
                .iter()
                .copied()
                .filter(|cmd| cmd.tab() == tab && allow(*cmd))
                .collect();
            let body = BODY_PX * scale;
            let mut w = dip(180, scale);
            for cmd in &cmds {
                w = w.max(text_width_px(cmd.label(), body).saturating_add(dip(28, scale)));
            }
            let ih = dip(34, scale);
            let pad = dip(6, scale);
            let y0 = btn_y + btn_h as i32 + dip(4, scale) as i32;
            for (i, cmd) in cmds.into_iter().enumerate() {
                items.push((
                    cmd,
                    Rect::new(tab_rect.x, y0 + pad as i32 + (i as u32 * ih) as i32, w, ih),
                ));
            }
        }
    }
    WordChrome {
        tabs,
        items,
        picks: Vec::new(),
    }
}

/// Roles continue the open format menu. Variants sit in a column to its right.
pub fn place_picks(chrome: &mut WordChrome, roles: &[String], variants: &[String], scale: f32) {
    let Some((_, first)) = chrome.items.first() else {
        return;
    };
    let last = chrome.items.last().unwrap().1;
    let ih = dip(34, scale);
    let gap = dip(8, scale) as i32;
    let mut y = last.y + last.h as i32;
    for (i, name) in roles.iter().enumerate() {
        chrome.picks.push((
            ChromeHit::VocabRole(i as u16),
            format!("Role: {name}"),
            Rect::new(first.x, y, first.w, ih),
        ));
        y += ih as i32;
    }
    let mut vy = first.y;
    for (i, name) in variants.iter().enumerate() {
        chrome.picks.push((
            ChromeHit::VocabVariant(i as u16),
            format!("Variant: {name}"),
            Rect::new(first.x + first.w as i32 + gap, vy, first.w, ih),
        ));
        vy += ih as i32;
    }
}

pub fn hit_at(chrome: &WordChrome, x: f64, y: f64) -> Option<ChromeHit> {
    for (hit, _, rect) in chrome.picks.iter().rev() {
        if rect.contains(x, y) {
            return Some(*hit);
        }
    }
    for (cmd, rect) in chrome.items.iter().rev() {
        if rect.contains(x, y) {
            return Some(ChromeHit::Command(*cmd));
        }
    }
    for (tab, rect) in &chrome.tabs {
        if rect.contains(x, y) {
            return Some(ChromeHit::Menu(*tab));
        }
    }
    None
}

pub fn point(chrome: &WordChrome, want: ChromeHit) -> Option<(f64, f64)> {
    let rect = match want {
        ChromeHit::Menu(tab) => chrome
            .tabs
            .iter()
            .find(|(id, _)| *id == tab)
            .map(|(_, r)| *r),
        ChromeHit::Command(cmd) => chrome
            .items
            .iter()
            .find(|(id, _)| *id == cmd)
            .map(|(_, r)| *r),
        ChromeHit::VocabRole(_) | ChromeHit::VocabVariant(_) => chrome
            .picks
            .iter()
            .find(|(hit, _, _)| *hit == want)
            .map(|(_, _, rect)| *rect),
        _ => None,
    }?;
    Some((
        rect.x as f64 + rect.w as f64 / 2.0,
        rect.y as f64 + rect.h as f64 / 2.0,
    ))
}

pub fn paint(
    buf: &mut [u32],
    width: u32,
    height: u32,
    chrome: &WordChrome,
    hover: Option<ChromeHit>,
    scale: f32,
) {
    let body = BODY_PX * scale;
    for (tab, rect) in &chrome.tabs {
        let hot = hover == Some(ChromeHit::Menu(*tab));
        let bg = if hot { 0x4A4A4E } else { 0x3A3A3C };
        fill_round_rect(buf, width, height, *rect, dip(8, scale), bg);
        let label = TABS
            .iter()
            .find(|(id, _)| id == tab)
            .map(|(_, s)| *s)
            .unwrap_or("");
        draw_text_centered(buf, width, height, *rect, label, 0xF5F5F7, body);
    }
    if chrome.items.is_empty() && chrome.picks.is_empty() {
        return;
    }
    let pad = dip(6, scale) as i32;
    paint_panel(
        buf,
        width,
        height,
        scale,
        pad,
        &chrome
            .items
            .iter()
            .map(|(_, rect)| *rect)
            .collect::<Vec<_>>(),
    );
    let roles: Vec<Rect> = chrome
        .picks
        .iter()
        .filter(|(hit, _, _)| matches!(hit, ChromeHit::VocabRole(_)))
        .map(|(_, _, rect)| *rect)
        .collect();
    let variants: Vec<Rect> = chrome
        .picks
        .iter()
        .filter(|(hit, _, _)| matches!(hit, ChromeHit::VocabVariant(_)))
        .map(|(_, _, rect)| *rect)
        .collect();
    if !roles.is_empty() {
        if let Some(menu) = panel_rect(pad, &{
            let mut all = chrome
                .items
                .iter()
                .map(|(_, rect)| *rect)
                .collect::<Vec<_>>();
            all.extend(roles);
            all
        }) {
            fill_round_rect(buf, width, height, menu, dip(8, scale), 0xFFFFFF);
        }
    }
    paint_panel(buf, width, height, scale, pad, &variants);
    for (cmd, rect) in &chrome.items {
        paint_label(
            buf,
            width,
            height,
            *rect,
            cmd.label(),
            hover == Some(ChromeHit::Command(*cmd)),
            body,
            scale,
        );
    }
    for (hit, label, rect) in &chrome.picks {
        paint_label(
            buf,
            width,
            height,
            *rect,
            label,
            hover == Some(*hit),
            body,
            scale,
        );
    }
}

fn paint_panel(buf: &mut [u32], width: u32, height: u32, scale: f32, pad: i32, rects: &[Rect]) {
    let Some(menu) = panel_rect(pad, rects) else {
        return;
    };
    fill_round_rect(buf, width, height, menu, dip(8, scale), 0xFFFFFF);
}

fn panel_rect(pad: i32, rects: &[Rect]) -> Option<Rect> {
    let first = *rects.first()?;
    let mut bottom = first.y + first.h as i32;
    for rect in rects {
        bottom = bottom.max(rect.y + rect.h as i32);
    }
    Some(Rect::new(
        first.x - pad,
        first.y - pad,
        first.w + pad as u32 * 2,
        (bottom - first.y) as u32 + pad as u32 * 2,
    ))
}

fn paint_label(
    buf: &mut [u32],
    width: u32,
    height: u32,
    rect: Rect,
    label: &str,
    hot: bool,
    body: f32,
    scale: f32,
) {
    if hot {
        fill_rect(buf, width, height, rect, 0xF2F2F7);
    }
    draw_text_px(
        buf,
        width,
        height,
        rect.x + dip(12, scale) as i32,
        rect.y + (rect.h.saturating_sub(dip(16, scale))) as i32 / 2,
        label,
        0x1A1A1A,
        body,
    );
}
