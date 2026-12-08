//! Headless clicks for the word menu. Each command changes State A or view state.

mod common;

use k2f_reader::ui::{ChromeHit, Command, MenuTab, Session};
use k2f_reader::AppState;

fn click(session: &mut Session, x: f64, y: f64) {
    session.pointer_down(x, y);
    session.pointer_up(x, y);
}

fn tab_of(cmd: Command) -> MenuTab {
    match cmd {
        Command::New
        | Command::Save
        | Command::SaveAs
        | Command::ExportPdf
        | Command::ExportPng => MenuTab::File,
        Command::Undo
        | Command::Redo
        | Command::Cut
        | Command::CopySel
        | Command::Paste
        | Command::SelectAll
        | Command::Find
        | Command::MoveEarlier
        | Command::MoveLater => MenuTab::Edit,
        Command::Paragraph
        | Command::H1
        | Command::H2
        | Command::H3
        | Command::H4
        | Command::ListItem
        | Command::Rule
        | Command::Table
        | Command::PageBreak => MenuTab::Insert,
        Command::Emphasis
        | Command::Underline
        | Command::Strike
        | Command::Link
        | Command::Super
        | Command::Sub
        | Command::RoleBody
        | Command::RoleH1 => MenuTab::Format,
        Command::ZoomIn | Command::ZoomOut | Command::ToggleEdit | Command::Page => MenuTab::View,
    }
}

fn click_cmd(session: &mut Session, cmd: Command) {
    let (x, y) = session
        .word_point(ChromeHit::Menu(tab_of(cmd)))
        .unwrap_or_else(|| panic!("{:?} tab", cmd));
    click(session, x, y);
    let (x, y) = session
        .word_point(ChromeHit::Command(cmd))
        .unwrap_or_else(|| panic!("{cmd:?} is not in the menu"));
    assert_eq!(session.chrome_hit(x, y), Some(ChromeHit::Command(cmd)));
    click(session, x, y);
}

fn editing() -> Session {
    let mut session =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    session.toggle_edit();
    let (x, y) = session
        .glyph_click_point("invoice.total", 0, false)
        .unwrap();
    click(&mut session, x, y);
    session
}

fn light(p: u32) -> bool {
    let r = (p >> 16) & 0xff;
    let g = (p >> 8) & 0xff;
    let b = p & 0xff;
    r > 180 && g > 180 && b > 180
}

fn ink_in(frame: &[u32], w: u32, x0: u32, x1: u32, y0: u32, y1: u32) -> u32 {
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            if light(frame[(y * w + x) as usize]) {
                n += 1;
            }
        }
    }
    n
}

/// The toolbar title and page line share the menu slot. They must not show
/// through File / Edit / Insert / Format / View.
#[test]
fn edit_menu_hides_the_document_title() {
    let mut view =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    let mut edit = editing();
    let w = 1280u32;
    let h = 820u32;
    view.set_window_size(w, h);
    edit.set_window_size(w, h);
    let view_frame = view.compose_frame(w, h);
    let edit_frame = edit.compose_frame(w, h);
    let file = edit.word_point(ChromeHit::Menu(MenuTab::File)).unwrap();
    let end = edit.word_point(ChromeHit::Menu(MenuTab::View)).unwrap();
    let x0 = (file.0 as u32).saturating_sub(20);
    let x1 = (end.0 as u32 + 20).min(w);
    let title = session_title_ink(&view_frame, w, x0, x1);
    assert!(
        title > 40,
        "invoice title should occupy the menu slot in view mode, got {title}"
    );
    let above = ink_in(&edit_frame, w, x0, x1, 0, 14);
    let below = ink_in(&edit_frame, w, x0, x1, 44, 56);
    assert_eq!(above, 0, "title glyphs above the menu labels");
    assert_eq!(below, 0, "page line below the menu labels");
    assert!(
        ink_in(&edit_frame, w, x0, x1, 14, 44) > 40,
        "menu labels themselves must still paint"
    );
}

fn session_title_ink(frame: &[u32], w: u32, x0: u32, x1: u32) -> u32 {
    ink_in(frame, w, x0, x1, 0, 56)
}

#[test]
fn menu_tabs_are_visible_while_editing() {
    let session = editing();
    for tab in [
        MenuTab::File,
        MenuTab::Edit,
        MenuTab::Insert,
        MenuTab::Format,
        MenuTab::View,
    ] {
        let (x, y) = session.word_point(ChromeHit::Menu(tab)).unwrap();
        assert_eq!(session.chrome_hit(x, y), Some(ChromeHit::Menu(tab)));
        assert!(y < 56.0, "tab sits in the toolbar");
    }
    let mut view =
        Session::new(AppState::open(&common::published_invoice_bytes()).unwrap()).unwrap();
    assert!(view.word_point(ChromeHit::Menu(MenuTab::File)).is_none());
}

#[test]
fn format_insert_find_and_undo_change_the_package() {
    let mut session = editing();
    for _ in 0..4 {
        session.move_body(false, true);
    }
    let before = session.body_root_json().unwrap();
    for cmd in [
        Command::Emphasis,
        Command::Underline,
        Command::Strike,
        Command::Super,
        Command::Sub,
    ] {
        click_cmd(&mut session, cmd);
        assert!(
            session.edit_error().is_none(),
            "{cmd:?} {}",
            session.edit_error().unwrap_or("")
        );
        assert_ne!(session.body_root_json().unwrap(), before, "{cmd:?}");
        assert!(session.body_matches_compile().unwrap(), "{cmd:?}");
    }
    session.prepare_link("https://example.com/invoice");
    click_cmd(&mut session, Command::Link);
    let json = session.body_root_json().unwrap();
    assert!(json.contains("https://example.com/invoice"), "{json}");
    assert!(session.body_matches_compile().unwrap());

    click_cmd(&mut session, Command::Undo);
    assert!(!session
        .body_root_json()
        .unwrap()
        .contains("https://example.com/invoice"));
    click_cmd(&mut session, Command::Redo);
    assert!(session
        .body_root_json()
        .unwrap()
        .contains("https://example.com/invoice"));

    session.prepare_find("Grand");
    click_cmd(&mut session, Command::Find);
    assert_eq!(session.body_caret().unwrap().0, "invoice.total");
    assert!(
        session.body_caret().unwrap().1 > 0
            || session
                .body_text("invoice.total")
                .unwrap()
                .starts_with("Grand")
    );

    let tree = session.body_root_json().unwrap();
    click_cmd(&mut session, Command::Paragraph);
    click_cmd(&mut session, Command::H1);
    click_cmd(&mut session, Command::H2);
    click_cmd(&mut session, Command::H3);
    click_cmd(&mut session, Command::PageBreak);
    let json = session.body_root_json().unwrap();
    assert!(json.len() > tree.len());
    assert!(json.contains("\"role\":\"h1\"") || json.contains("\"role\": \"h1\""));
    assert!(json.contains("\"h2\""));
    assert!(json.contains("\"h3\""));
    assert!(json.contains("page") || json.contains("break_before"));
    assert!(session.body_matches_compile().unwrap());
    assert!(
        session.edit_error().is_none(),
        "{}",
        session.edit_error().unwrap_or("")
    );

    let (x, y) = session
        .glyph_click_point("invoice.total", 0, false)
        .unwrap();
    click(&mut session, x, y);
    click_cmd(&mut session, Command::SelectAll);
    click_cmd(&mut session, Command::CopySel);
    click_cmd(&mut session, Command::Paste);
    assert!(
        session.edit_error().is_none(),
        "{}",
        session.edit_error().unwrap_or("")
    );
    assert!(session.body_matches_compile().unwrap());

    click_cmd(&mut session, Command::RoleBody);
    assert!(session.body_matches_compile().unwrap());
    click_cmd(&mut session, Command::RoleH1);
    assert!(session.body_root_json().unwrap().contains("h1"));
}

#[test]
fn file_and_view_commands_change_session_state() {
    let bytes = common::published_invoice_bytes();
    let path = common::write_k2f(&common::scratch("menu-save"), &bytes);
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.set_source_path(Some(path.clone()));
    session.toggle_edit();
    let (x, y) = session
        .glyph_click_point("invoice.total", 0, false)
        .unwrap();
    click(&mut session, x, y);
    session.type_text("Z");
    click_cmd(&mut session, Command::Save);
    assert!(!session.is_editing());

    session.toggle_edit();
    let (x, y) = session
        .glyph_click_point("invoice.total", 0, false)
        .unwrap();
    click(&mut session, x, y);
    click_cmd(&mut session, Command::SaveAs);
    assert!(session.take_staged_save().is_some());

    click_cmd(&mut session, Command::ExportPdf);
    assert!(session.pdf_dialog_open());
    session.close_pdf_dialog();
    click_cmd(&mut session, Command::ExportPng);
    assert_eq!(
        session.app().unwrap().export_format(),
        k2f_reader::ui::ExportFormat::Png
    );
    assert!(session.export_requested());

    let zoom = session.app().unwrap().zoom();
    click_cmd(&mut session, Command::ZoomIn);
    assert!(session.app().unwrap().zoom() > zoom);
    click_cmd(&mut session, Command::ZoomOut);
    click_cmd(&mut session, Command::Page);
    let note = session.notice().unwrap_or("");
    assert!(note.contains("Page"), "{note}");

    click_cmd(&mut session, Command::New);
    assert_eq!(session.body_text("body"), Some(String::new()));
    assert!(!session.body_root_json().unwrap().contains("invoice.total"));
    assert!(session.is_editing());
    let on_disk = std::fs::read(&path).unwrap();
    click_cmd(&mut session, Command::Save);
    assert!(session.take_staged_save().is_some());
    assert_eq!(std::fs::read(&path).unwrap(), on_disk);

    click_cmd(&mut session, Command::ToggleEdit);
    assert!(!session.is_editing());
}

#[test]
fn cut_variant_and_theme_inserts_change_state() {
    let mut session = editing();
    session.move_body(false, true);
    let before = session.body_text("invoice.total").unwrap();
    click_cmd(&mut session, Command::Cut);
    assert_ne!(session.body_text("invoice.total").unwrap(), before);
    assert!(session.body_matches_compile().unwrap());
    click_cmd(&mut session, Command::Undo);
    assert_eq!(session.body_text("invoice.total").unwrap(), before);

    let (x, y) = session
        .word_point(ChromeHit::Menu(MenuTab::Format))
        .unwrap();
    click(&mut session, x, y);
    let role = session.style_role_hit("table_row_cell").unwrap();
    let (x, y) = session.word_point(role).unwrap();
    assert_eq!(session.chrome_hit(x, y), Some(role));
    click(&mut session, x, y);
    assert!(session.body_root_json().unwrap().contains("table_row_cell"));
    assert!(
        session.edit_error().is_none(),
        "{}",
        session.edit_error().unwrap_or("")
    );

    let (x, y) = session
        .word_point(ChromeHit::Menu(MenuTab::Format))
        .unwrap();
    click(&mut session, x, y);
    let variant = session.style_variant_hit("alt").unwrap();
    let (x, y) = session.word_point(variant).unwrap();
    assert_eq!(session.chrome_hit(x, y), Some(variant));
    click(&mut session, x, y);
    assert!(session.body_root_json().unwrap().contains("alt"));
    assert!(session.body_matches_compile().unwrap());

    let bytes = rich_bytes();
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.toggle_edit();
    let (x, y) = session.glyph_click_point("root.p", 0, false).unwrap();
    click(&mut session, x, y);
    for cmd in [
        Command::H4,
        Command::ListItem,
        Command::Rule,
        Command::Table,
    ] {
        click_cmd(&mut session, cmd);
        assert!(
            session.edit_error().is_none(),
            "{cmd:?} {}",
            session.edit_error().unwrap_or("")
        );
        assert!(session.body_matches_compile().unwrap(), "{cmd:?}");
    }
    let json = session.body_root_json().unwrap();
    assert!(json.contains("\"h4\"") || json.contains("\"role\":\"h4\"") || json.contains("h4"));
    assert!(json.contains("list_item"));
    assert!(json.contains("rule"));
    assert!(json.contains("table"));
}

fn rich_bytes() -> Vec<u8> {
    use k2f_core::{CanvasMode, Manifest, NodeContent, PageConfig, Pt, SemanticNode};
    use std::collections::BTreeMap;
    let font = std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/fonts/Roboto-Regular.ttf"),
    )
    .unwrap();
    let theme = r##"{
      "palette": { "black": "#000000" },
      "font_aliases": { "default": "Roboto-Regular" },
      "roles": {
        "document": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
        "body": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black", "variants": { "note": {} } },
        "h1": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
        "h2": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
        "h3": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
        "h4": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
        "list_item": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
        "rule": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
        "table": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" }
      }
    }"##;
    let root = SemanticNode {
        id: "root".into(),
        role: "document".into(),
        content: NodeContent::Container {
            children: vec![SemanticNode {
                id: "root.p".into(),
                role: "body".into(),
                content: NodeContent::Text("Hello".into()),
                ..Default::default()
            }],
        },
        ..Default::default()
    };
    let manifest = Manifest {
        title: "rich".into(),
        canvas_mode: CanvasMode::Paged,
        page_config: PageConfig {
            width: Pt(595_000),
            height: Pt(842_000),
            margin: [Pt(36_000); 4],
        },
        root,
        running_blocks: vec![],
    };
    let mut fonts = BTreeMap::new();
    fonts.insert("assets/fonts/Roboto-Regular.ttf".into(), font);
    let package = k2f_package::Package::from_engine_parts(
        "rich".into(),
        None,
        None,
        manifest,
        theme.into(),
        fonts,
        BTreeMap::new(),
    )
    .unwrap();
    let mut session = k2f_edit::EditSession::open(package).unwrap();
    session.publish().unwrap()
}

fn saved_lock_view_has_no_caret() {
    let bytes = common::published_invoice_bytes();
    let path = common::write_k2f(&common::scratch("menu-view"), &bytes);
    let mut session = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    session.set_source_path(Some(path));
    session.toggle_edit();
    let (x, y) = session
        .glyph_click_point("invoice.total", 0, false)
        .unwrap();
    click(&mut session, x, y);
    session.type_text("Q");
    session.save_body().unwrap();
    assert!(!session.is_editing());
    let (w, h) = session.scaled_size();
    session.set_window_size(w, h);
    let painted = session.compose_frame(w, h);
    let caret = painted.iter().filter(|px| **px == 0xFF1A1A1A).count();
    let mut plain = Session::new(AppState::open(&bytes).unwrap()).unwrap();
    plain.set_window_size(w, h);
    let bare = plain.compose_frame(w, h);
    assert_eq!(caret, bare.iter().filter(|px| **px == 0xFF1A1A1A).count());
}
