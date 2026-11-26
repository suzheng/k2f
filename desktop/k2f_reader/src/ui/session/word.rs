//! Menu commands. One method per command; the toolbar and the macOS menu both call it.

use super::super::chrome::page_status_label;
use super::super::commands::{self, Command};
use super::super::hud::{dip, toolbar_layout_at, ChromeHit, BTN_H, GAP};
use super::Session;
use crate::export::ExportFormat;
use k2f_edit::{SiblingStep, NO_NODE_POSITION};

impl Session {
    pub fn style_role_hit(&self, name: &str) -> Option<ChromeHit> {
        let index = self
            .body
            .as_ref()?
            .style_roles()
            .iter()
            .position(|role| role == name)?;
        Some(ChromeHit::VocabRole(index as u16))
    }

    pub fn style_variant_hit(&self, name: &str) -> Option<ChromeHit> {
        let index = self
            .body
            .as_ref()?
            .style_variants()
            .iter()
            .position(|variant| variant == name)?;
        Some(ChromeHit::VocabVariant(index as u16))
    }

    pub fn prepare_find(&mut self, query: &str) {
        self.find_query = query.to_string();
    }

    pub fn prepare_link(&mut self, url: &str) {
        self.link_url = url.to_string();
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn export_requested(&self) -> bool {
        self.export_request
    }

    pub fn take_export_request(&mut self) -> bool {
        let was = self.export_request;
        self.export_request = false;
        was
    }

    pub fn word_point(&self, hit: ChromeHit) -> Option<(f64, f64)> {
        if !self.is_editing() {
            return None;
        }
        commands::point(&self.word_chrome(), hit)
    }

    pub(super) fn word_hit(&self, x: f64, y: f64) -> Option<ChromeHit> {
        if !self.is_editing() {
            return None;
        }
        commands::hit_at(&self.word_chrome(), x, y)
    }

    pub(super) fn accept_word(&mut self, hit: ChromeHit) {
        match hit {
            ChromeHit::Menu(tab) => {
                self.word_menu = if self.word_menu == Some(tab) {
                    None
                } else {
                    Some(tab)
                };
            }
            ChromeHit::Command(cmd) => {
                self.word_menu = None;
                self.run_command(cmd);
            }
            ChromeHit::VocabRole(index) => {
                self.word_menu = None;
                self.edit.clear_error();
                if let Err(err) = self.pick_role(index) {
                    self.edit.set_error(err);
                }
            }
            ChromeHit::VocabVariant(index) => {
                self.word_menu = None;
                self.edit.clear_error();
                if let Err(err) = self.pick_variant(index) {
                    self.edit.set_error(err);
                }
            }
            _ => {}
        }
    }

    /// Cmd/Ctrl shortcuts. Copy returns false so the window also copies plain text.
    pub fn command_key(&mut self, ch: char, shift: bool) -> bool {
        if !self.is_editing() {
            return false;
        }
        let cmd = match (ch.to_ascii_lowercase(), shift) {
            ('z', false) => Command::Undo,
            ('z', true) => Command::Redo,
            ('b', false) => Command::Emphasis,
            ('a', false) => Command::SelectAll,
            ('x', false) => Command::Cut,
            ('v', false) => Command::Paste,
            ('f', false) => Command::Find,
            ('c', false) => {
                let _ = self.dispatch(Command::CopySel);
                return false;
            }
            _ => return false,
        };
        self.run_command(cmd);
        true
    }

    pub fn run_command(&mut self, cmd: Command) {
        self.edit.clear_error();
        let result = self.dispatch(cmd);
        if let Err(err) = result {
            self.edit.set_error(err);
        }
    }

    pub(super) fn paint_word_menu(&self, buf: &mut [u32], win_w: u32, win_h: u32) {
        if !self.is_editing() {
            return;
        }
        commands::paint(
            buf,
            win_w,
            win_h,
            &self.word_chrome(),
            self.hover,
            self.scale,
        );
    }

    fn dispatch(&mut self, cmd: Command) -> Result<(), String> {
        match cmd {
            Command::New => self.cmd_new(),
            Command::Save => self.cmd_save(),
            Command::SaveAs => self.cmd_save_as(),
            Command::ExportPdf => {
                self.open_pdf_dialog();
                Ok(())
            }
            Command::ExportPng => {
                if let Some(app) = self.app.as_mut() {
                    app.set_export_format(ExportFormat::Png);
                }
                self.export_request = true;
                Ok(())
            }
            Command::Undo => self.edit_op(|body| body.undo().map(|_| ())),
            Command::Redo => self.edit_op(|body| body.redo().map(|_| ())),
            Command::Cut => self.edit_op(|body| body.cut()),
            Command::CopySel => {
                self.body
                    .as_mut()
                    .ok_or_else(|| "not editing".to_string())?
                    .copy_selection();
                Ok(())
            }
            Command::Paste => self.edit_op(|body| body.paste().map(|_| ())),
            Command::SelectAll => {
                self.body
                    .as_mut()
                    .ok_or_else(|| "not editing".to_string())?
                    .select_all();
                Ok(())
            }
            Command::Find => {
                let query = self.find_query.clone();
                if query.is_empty() {
                    return Err("Find needs text".into());
                }
                self.edit_op(|body| body.find(&query).map(|_| ()))
            }
            Command::Paragraph => self.edit_op(|body| body.insert_paragraph().map(|_| ())),
            Command::H1 => self.edit_op(|body| body.insert_heading(1).map(|_| ())),
            Command::H2 => self.edit_op(|body| body.insert_heading(2).map(|_| ())),
            Command::H3 => self.edit_op(|body| body.insert_heading(3).map(|_| ())),
            Command::H4 => self.edit_op(|body| body.insert_heading(4).map(|_| ())),
            Command::ListItem => self.edit_op(|body| body.insert_list_near_caret().map(|_| ())),
            Command::Rule => self.edit_op(|body| body.insert_rule().map(|_| ())),
            Command::Table => self.edit_op(|body| body.insert_table().map(|_| ())),
            Command::PageBreak => self.edit_op(|body| body.insert_page_break().map(|_| ())),
            Command::Emphasis => self.edit_op(|body| body.toggle_emphasis()),
            Command::Underline => {
                self.edit_op(|body| body.toggle_modifier("underline", "underline"))
            }
            Command::Strike => self.edit_op(|body| body.toggle_modifier("strikethrough", "strike")),
            Command::Link => {
                let url = self.link_url.clone();
                self.edit_op(|body| body.set_link(&url))
            }
            Command::Super => self.edit_op(|body| body.toggle_modifier("superscript", "sup")),
            Command::Sub => self.edit_op(|body| body.toggle_modifier("subscript", "sub")),
            Command::RoleBody => self.role_of_caret("body"),
            Command::RoleH1 => self.role_of_caret("h1"),
            Command::ZoomIn => {
                self.apply(super::super::input::Action::ZoomIn);
                Ok(())
            }
            Command::ZoomOut => {
                self.apply(super::super::input::Action::ZoomOut);
                Ok(())
            }
            Command::ToggleEdit => {
                self.toggle_edit();
                Ok(())
            }
            Command::MoveEarlier => self.move_caret(SiblingStep::Earlier),
            Command::MoveLater => self.move_caret(SiblingStep::Later),
            Command::Page => {
                if let Some(app) = self.app.as_ref() {
                    self.notice = Some(page_status_label(app));
                }
                Ok(())
            }
        }
    }

    fn edit_op(
        &mut self,
        op: impl FnOnce(&mut k2f_edit::EditSession) -> Result<(), k2f_edit::EditError>,
    ) -> Result<(), String> {
        let body = self
            .body
            .as_mut()
            .ok_or_else(|| "not editing".to_string())?;
        op(body).map_err(|err| err.to_string())?;
        self.sync_body(false);
        Ok(())
    }

    fn move_caret(&mut self, step: SiblingStep) -> Result<(), String> {
        let id = self
            .body
            .as_ref()
            .and_then(|body| body.caret())
            .map(|caret| caret.node_id.clone())
            .ok_or_else(|| format!("Move needs a caret. {NO_NODE_POSITION}"))?;
        self.edit_op(move |body| body.move_sibling(&id, step))
    }

    fn role_of_caret(&mut self, role: &str) -> Result<(), String> {
        let id = self
            .body
            .as_ref()
            .and_then(|body| body.caret())
            .map(|caret| caret.node_id.clone())
            .ok_or_else(|| "format commands need a caret".to_string())?;
        let body = self
            .body
            .as_mut()
            .ok_or_else(|| "not editing".to_string())?;
        body.set_role(&id, role, None)
            .map_err(|err| err.to_string())?;
        self.sync_body(false);
        Ok(())
    }

    fn cmd_new(&mut self) -> Result<(), String> {
        let template = self
            .body
            .as_ref()
            .map(|body| body.package().clone())
            .ok_or_else(|| "not editing".to_string())?;
        let package = k2f_edit::EditSession::blank_from(&template);
        self.clear_geometry_wait();
        self.body = Some(k2f_edit::EditSession::open(package).map_err(|err| err.to_string())?);
        self.source_path = None;
        self.staged_save = None;
        self.sync_body(false);
        Ok(())
    }

    fn pick_role(&mut self, index: u16) -> Result<(), String> {
        let role = self
            .body
            .as_ref()
            .and_then(|body| body.style_roles().get(index as usize).cloned())
            .ok_or_else(|| "unknown role".to_string())?;
        let body = self
            .body
            .as_mut()
            .ok_or_else(|| "not editing".to_string())?;
        body.set_caret_role(&role).map_err(|err| err.to_string())?;
        self.sync_body(false);
        Ok(())
    }

    fn pick_variant(&mut self, index: u16) -> Result<(), String> {
        let variant = self
            .body
            .as_ref()
            .and_then(|body| body.style_variants().get(index as usize).cloned())
            .ok_or_else(|| "unknown variant".to_string())?;
        let body = self
            .body
            .as_mut()
            .ok_or_else(|| "not editing".to_string())?;
        body.set_caret_variant(&variant)
            .map_err(|err| err.to_string())?;
        self.sync_body(false);
        Ok(())
    }

    fn cmd_save(&mut self) -> Result<(), String> {
        if self.source_path.is_none() {
            return self.cmd_save_as();
        }
        self.save_body().map(|_| ()).map_err(|err| err.to_string())
    }

    fn cmd_save_as(&mut self) -> Result<(), String> {
        let bytes = self
            .body
            .as_mut()
            .ok_or_else(|| "not editing".to_string())?
            .publish()
            .map_err(|err| err.to_string())?;
        self.staged_save = Some(super::StagedSave::NeedsPath(bytes));
        Ok(())
    }

    fn word_chrome(&self) -> commands::WordChrome {
        let app = match self.app.as_ref() {
            Some(app) => app,
            None => {
                return commands::WordChrome {
                    tabs: Vec::new(),
                    items: Vec::new(),
                    picks: Vec::new(),
                }
            }
        };
        let layout = toolbar_layout_at(
            self.win_w,
            app.export_format().action_label(),
            &super::super::chrome::zoom_label(app),
            self.scale,
            true,
            true,
            self.show_save_button(),
        );
        let left = layout
            .save
            .or(layout.edit)
            .map(|rect| rect.x + rect.w as i32 + dip(GAP, self.scale) as i32)
            .unwrap_or(layout.open.x + layout.open.w as i32);
        let allow = |cmd: Command| {
            cmd.needs_role()
                .map(|role| self.body.as_ref().is_some_and(|body| body.has_role(role)))
                .unwrap_or(true)
        };
        let mut chrome = commands::layout(
            left,
            layout.open.y,
            dip(BTN_H, self.scale),
            layout.reload.x - dip(GAP, self.scale) as i32,
            self.scale,
            self.word_menu,
            allow,
        );
        if self.word_menu == Some(super::super::commands::MenuTab::Format) {
            let roles = self
                .body
                .as_ref()
                .map(|body| body.style_roles())
                .unwrap_or_default();
            let variants = self
                .body
                .as_ref()
                .map(|body| body.style_variants())
                .unwrap_or_default();
            commands::place_picks(&mut chrome, &roles, &variants, self.scale);
        }
        chrome
    }
}

pub(super) fn is_word(hit: ChromeHit) -> bool {
    matches!(
        hit,
        ChromeHit::Menu(_)
            | ChromeHit::Command(_)
            | ChromeHit::VocabRole(_)
            | ChromeHit::VocabVariant(_)
    )
}
