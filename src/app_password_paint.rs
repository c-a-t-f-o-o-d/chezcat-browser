//! Browser-owned password controls. Painting never reads a stored secret except
//! through the parent's authenticated, expiring reveal accessor.
use super::*;

const PASSWORD_ROW: i32 = 58;
const LIST_HEADER: i32 = 34;
const DETAIL_HEIGHT: i32 = 384;

fn notice_height(panel: &BrowserPanel) -> i32 {
    if panel.error.is_empty() { 0 } else { 62 }
}

fn clip(canvas: &mut Canvas, rect: Rect) {
    canvas.set_clip(Some(crate::paint::ClipRect::new(rect.x, rect.y, rect.w.max(0), rect.h.max(0))));
}

fn intersection(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    Rect { x, y, w: (a.x + a.w).min(b.x + b.w).saturating_sub(x).max(0),
        h: (a.y + a.h).min(b.y + b.h).saturating_sub(y).max(0) }
}

fn text_line(canvas: &mut Canvas, text: &str, x: i32, y: i32, width: i32, scale: i32, color: u32) {
    canvas.text(x, y, &canvas.fit_text(text, width.max(0), scale), scale, color);
}

// Metadata and UI messages only. Revealed passwords are drawn directly under a
// bounded clip so this helper never allocates a display copy of a secret.
fn message_lines(canvas: &mut Canvas, text: &str, rect: Rect, lines: usize, color: u32) {
    if rect.w <= 0 { return; }
    let font = canvas.ui_font_spec(1);
    let text = if text.contains(['\r', '\t']) {
        std::borrow::Cow::Owned(text.replace('\r', "").replace('\t', "    "))
    } else { std::borrow::Cow::Borrowed(text) };
    let mut remaining = text.trim();
    for row in 0..lines {
        if remaining.is_empty() { break; }
        if row + 1 == lines {
            text_line(canvas, remaining, rect.x, rect.y + row as i32 * 16, rect.w, 1, color);
            break;
        }
        let line = remaining.split('\n').next().unwrap_or(remaining);
        let count = font.as_ref().map_or_else(
            || (rect.w / 6) as usize,
            |font| font.shape(line).fitting_count(0, rect.w));
        let end = line.char_indices().nth(count).map_or(line.len(), |(index, _)| index);
        if end == 0 { break; }
        let split = if end == line.len() { end } else {
            line[..end].rfind(char::is_whitespace).filter(|index| *index > 0).unwrap_or(end)
        };
        canvas.text(rect.x, rect.y + row as i32 * 16, &remaining[..split], 1, color);
        remaining = remaining[split..].trim_start();
    }
}

// The authenticated accessor retains ownership of the secret. Process only one
// scalar at a time: temporary glyph records never contain the complete password,
// and the existing font cache receives glyph bitmaps, not a text sequence.
fn revealed_password_text(canvas: &mut Canvas, text: &str, x: i32, y: i32, color: u32) {
    let Some(font) = canvas.ui_font_spec(2) else {
        // The original bitmap renderer already streams characters directly.
        canvas.styled_text(x, y, text, 2, color, false);
        return;
    };
    let mut pen = crate::text::Pen::default();
    let mut top = y;
    for character in text.chars() {
        match character {
            '\r' => continue,
            '\n' => {
                pen = crate::text::Pen::default();
                top = top.saturating_add(font.line_height().max(18));
                continue;
            }
            '\t' => {
                for _ in 0..4 { font.advance_pen(&mut pen, ' '); }
                continue;
            }
            _ => {}
        }
        let mut buffer = [0u8; 4];
        let glyph = character.encode_utf8(&mut buffer);
        let end = font.advance_pen(&mut pen, character);
        let origin = end.saturating_sub(font.measure(glyph));
        canvas.text(x.saturating_add(origin), top, glyph, 2, color);
    }
}

impl App {
    fn password_toolbar_height(&self) -> i32 {
        if self.width < 600 { 104 } else { 54 }
    }

    pub(in crate::app::browser_ui) fn password_visible_rows(&self) -> usize {
        if self.width < 760 { return 3; }
        let notice = self.browser_panel.as_ref().map_or(0, notice_height);
        ((self.browser_body().h - self.password_toolbar_height() - notice - LIST_HEADER - 16)
            / PASSWORD_ROW).clamp(1, 6) as usize
    }

    pub(in crate::app::browser_ui) fn password_list_rect(&self) -> Rect {
        let body = self.browser_body();
        let (scroll, notice) = self.browser_panel.as_ref()
            .map_or((0, 0), |panel| (panel.scroll, notice_height(panel)));
        Rect {
            x: body.x,
            y: body.y + notice + self.password_toolbar_height() + 8 - scroll,
            w: if self.width >= 760 { (body.w * 2 / 5).clamp(260, 340) } else { body.w },
            h: LIST_HEADER + self.password_visible_rows() as i32 * PASSWORD_ROW + 8,
        }
    }

    fn password_detail_rect(&self) -> Rect {
        let body = self.browser_body();
        let list = self.password_list_rect();
        if self.width >= 760 {
            Rect { x: list.x + list.w + 20, y: list.y,
                w: (body.w - list.w - 20).max(1), h: DETAIL_HEIGHT }
        } else {
            Rect { x: body.x, y: list.y + list.h + 16, w: body.w, h: DETAIL_HEIGHT }
        }
    }

    fn password_editor_rect(&self, body: Rect, panel: &BrowserPanel) -> Rect {
        let width = body.w.min(640);
        Rect { x: body.x + (body.w - width) / 2,
            y: body.y + notice_height(panel) - panel.scroll, w: width, h: 392 }
    }

    pub(in crate::app::browser_ui) fn password_content_height(&self) -> i32 {
        let Some(panel) = &self.browser_panel else { return 0; };
        let Some(passwords) = &panel.passwords else { return 0; };
        match passwords.mode {
            Mode::List => {
                let list = self.password_list_rect();
                let detail = self.password_detail_rect();
                (list.y + list.h).max(detail.y + detail.h) - self.browser_body().y + panel.scroll + 12
            }
            Mode::Edit { .. } => notice_height(panel) + 404,
            Mode::ConfirmDelete { .. } => notice_height(panel) + 278,
        }
    }

    pub(in crate::app::browser_ui) fn password_controls(&self, body: Rect, panel: &BrowserPanel) -> Vec<Control> {
        let mut controls = vec![Control { action: Action::Close,
            rect: Rect { x: (self.width - 52).max(0), y: self.chrome_bottom() + 12, w: 32, h: 32 },
            label: "Close", enabled: true }];
        let Some(passwords) = &panel.passwords else { return controls; };
        let available = self.password_store.is_some();
        let mut add = |command, rect, label, enabled| controls.push(Control {
            action: Action::Password(command), rect, label, enabled,
        });
        let y = body.y + notice_height(panel) - panel.scroll;
        match passwords.mode {
            Mode::List => {
                if self.width < 600 {
                    let half = (body.w - 8).max(2) / 2;
                    add(Command::Search, Rect { x: body.x, y, w: body.w, h: 40 }, "", true);
                    add(Command::Add, Rect { x: body.x, y: y + 50, w: half, h: 36 }, "Add password", available);
                    add(Command::Reload, Rect { x: body.x + half + 8, y: y + 50,
                        w: (body.w - half - 8).max(1), h: 36 }, "Reload", true);
                } else {
                    add(Command::Search, Rect { x: body.x, y, w: (body.w - 266).max(1), h: 40 }, "", true);
                    add(Command::Add, Rect { x: body.x + body.w - 252, y, w: 144, h: 40 }, "Add password", available);
                    add(Command::Reload, Rect { x: body.x + body.w - 96, y, w: 96, h: 40 }, "Reload", true);
                }
                let list = self.password_list_rect();
                for (offset, id) in self.password_ids().into_iter().skip(panel.first)
                    .take(self.password_visible_rows()).enumerate() {
                    add(Command::Row(id), Rect { x: list.x + 8,
                        y: list.y + LIST_HEADER + offset as i32 * PASSWORD_ROW,
                        w: (list.w - 16).max(1), h: PASSWORD_ROW - 4 }, "", available);
                }
                if self.password_selected().is_some() {
                    let detail = self.password_detail_rect();
                    let inside = (detail.w - 32).max(1);
                    let half = (inside - 8).max(2) / 2;
                    let button = |column: i32, row: i32| Rect {
                        x: detail.x + 16 + column * (half + 8),
                        y: detail.y + 234 + row * 46, w: half, h: 36,
                    };
                    let revealed = self.password_revealed_text().is_some();
                    add(Command::Reveal, button(0, 0), if revealed { "Hide password" } else { "Show password" }, available);
                    add(Command::Copy, button(1, 0), "Copy password", available);
                    add(Command::Fill, Rect { x: detail.x + 16, y: detail.y + 280, w: inside, h: 36 }, "Fill on this page", available);
                    add(Command::Edit, button(0, 2), "Edit", available);
                    add(Command::Delete, button(1, 2), "Delete", available);
                }
            }
            Mode::Edit { id, offered } => {
                let card = self.password_editor_rect(body, panel);
                let field = |offset| Rect { x: card.x + 18, y: card.y + offset,
                    w: (card.w - 36).max(1), h: 40 };
                add(Command::Site, field(76), "", available && !offered);
                add(Command::Username, field(154), "", available);
                add(Command::Secret, field(232), "", available);
                let half = ((card.w - 44).max(2) / 2).max(1);
                add(Command::Save, Rect { x: card.x + 18, y: card.y + 330, w: half, h: 40 },
                    if id.is_some() { "Update password" } else if offered { "Save sign-in" } else { "Save password" }, available);
                add(Command::Back, Rect { x: card.x + 26 + half, y: card.y + 330, w: half, h: 40 },
                    if offered { "Not now" } else { "Cancel" }, true);
            }
            Mode::ConfirmDelete { .. } => {
                let card = self.password_editor_rect(body, panel);
                let half = ((card.w - 44).max(2) / 2).max(1);
                add(Command::ConfirmDelete, Rect { x: card.x + 18, y: card.y + 206, w: half, h: 40 }, "Delete password", available);
                add(Command::Back, Rect { x: card.x + 26 + half, y: card.y + 206, w: half, h: 40 }, "Keep password", true);
            }
        }
        controls
    }

    pub(in crate::app::browser_ui) fn draw_password_panel(&self, canvas: &mut Canvas) {
        let Some(panel) = &self.browser_panel else { return; };
        let Some(passwords) = &panel.passwords else { return; };
        let palette = self.browser_palette();
        let body = self.browser_body();
        let top = self.chrome_bottom();
        let bottom = self.content_bottom();
        let entire = Rect { x: 0, y: top, w: self.width, h: (bottom - top).max(0) };
        clip(canvas, entire);
        canvas.fill_rect(0, top, self.width, entire.h, palette.background);
        canvas.fill_rect(0, top, self.width, self.browser_header_height() - 5, palette.panel);
        canvas.fill_rect(body.x, body.y - 5, body.w, 1, palette.border);
        ui::rounded_rect(canvas, (body.x, top + 12, 32, 32), 9.0, palette.chrome);
        ui::icon(canvas, Icon::Key, body.x + 5, top + 17, 22, palette.chrome_text, palette.chrome_accent);
        let title = match passwords.mode {
            Mode::List => "Passwords",
            Mode::Edit { id: Some(_), .. } => "Update password",
            Mode::Edit { offered: true, .. } => "Save sign-in",
            Mode::Edit { .. } => "Add password",
            Mode::ConfirmDelete { .. } => "Delete password",
        };
        text_line(canvas, title, body.x + 44, top + 17, (self.width - body.x - 112).max(0), 2, palette.foreground);
        if self.browser_header_height() >= PANEL_HEADER {
            text_line(canvas, "On this computer only. No account or sync.", body.x + 44,
                top + 40, (self.width - body.x - 104).max(0), 1, palette.muted);
        }
        let footer = bottom - self.browser_footer_height() + 2;
        canvas.fill_rect(0, footer, self.width, self.browser_footer_height(), palette.panel);
        canvas.fill_rect(body.x, footer, body.w, 1, palette.border);
        text_line(canvas, "System verification protects access to saved passwords.", body.x, footer + 18, body.w, 1, palette.muted);

        clip(canvas, body);
        if !panel.error.is_empty() {
            let message = Rect { x: body.x, y: body.y - panel.scroll, w: body.w, h: 54 };
            ui::rounded_rect(canvas, message.tuple(), 8.0, palette.panel);
            ui::rounded_border(canvas, message.tuple(), 8.0, 1.0, palette.error);
            message_lines(canvas, &panel.error, Rect { x: message.x + 12, y: message.y + 10,
                w: (message.w - 24).max(0), h: 42 }, 3, palette.error);
        }
        match passwords.mode {
            Mode::List => self.paint_password_list(canvas, body, panel, passwords, palette),
            Mode::Edit { id, offered } => {
                let card = self.password_editor_rect(body, panel);
                ui::rounded_rect(canvas, card.tuple(), 12.0, palette.panel);
                ui::rounded_border(canvas, card.tuple(), 12.0, 1.0, palette.border);
                text_line(canvas, "Save on this computer", card.x + 18, card.y + 20, card.w - 36, 2, palette.foreground);
                for (label, offset) in [
                    (if offered { "Website from this sign-in" } else { "Website" }, 56),
                    ("Username", 134),
                    (if id.is_some() && !offered { "New password (optional)" } else { "Password" }, 212),
                ] {
                    text_line(canvas, label, card.x + 18, card.y + offset, card.w - 36, 1, palette.muted);
                }
                let help = if id.is_some() && !offered {
                    "Leave the password blank to keep your saved password. New text stays hidden while editing."
                } else {
                    "Your password stays hidden while editing. It is not synced to other devices."
                };
                message_lines(canvas, help,
                    Rect { x: card.x + 18, y: card.y + 288, w: (card.w - 36).max(0), h: 32 }, 2, palette.muted);
            }
            Mode::ConfirmDelete { id } => {
                let mut card = self.password_editor_rect(body, panel);
                card.h = 266;
                ui::rounded_rect(canvas, card.tuple(), 12.0, palette.panel);
                ui::rounded_border(canvas, card.tuple(), 12.0, 1.0, palette.border);
                text_line(canvas, "Delete this saved password?", card.x + 18, card.y + 22, card.w - 36, 2, palette.foreground);
                if let Some(entry) = self.password_store.as_ref().and_then(|store| store.record(id)) {
                    text_line(canvas, &entry.origin, card.x + 18, card.y + 68, card.w - 36, 1, palette.foreground);
                    text_line(canvas, &entry.username, card.x + 18, card.y + 92, card.w - 36, 1, palette.muted);
                }
                message_lines(canvas, "Only the saved copy in ChezCat is removed. Your account on the website stays unchanged.",
                    Rect { x: card.x + 18, y: card.y + 134, w: (card.w - 36).max(0), h: 48 }, 3, palette.muted);
            }
        }

        for control in self.password_controls(body, panel) {
            let focused = panel.focus == control.action;
            let hovered = panel.hover == Some(control.action) && control.enabled;
            let pressed = hovered && panel.pressed == Some(control.action);
            if control.action == Action::Close {
                clip(canvas, entire);
                panel_button(canvas, &control, focused, hovered, pressed, palette);
                clip(canvas, body);
                continue;
            }
            let Action::Password(command) = control.action else { continue; };
            match command {
                Command::Row(_) => {},
                Command::Search | Command::Site | Command::Username => {
                    let editor = match command {
                        Command::Search => &passwords.query,
                        Command::Site => &passwords.site,
                        _ => &passwords.username,
                    };
                    let mut field_palette = palette;
                    if !control.enabled { field_palette.foreground = palette.muted; }
                    field_themed(canvas, editor, control.rect.tuple(), focused && control.enabled, field_palette);
                    if editor.chars.is_empty() && (!focused || command == Command::Search) {
                        let hint = if command == Command::Search { "Search saved passwords" }
                            else if command == Command::Site { "https://example.com" } else { "Username or email" };
                        let scale = if canvas.text_width(hint, 2) + 24 <= control.rect.w { 2 } else { 1 };
                        text_line(canvas, hint, control.rect.x + 12,
                            control.rect.y + (control.rect.h - 7 * scale) / 2,
                            control.rect.w - 24, scale, palette.muted);
                    }
                }
                Command::Secret => {
                    let masked = Editor { chars: vec!['*'; passwords.secret.chars.len()],
                        cursor: passwords.secret.cursor, anchor: passwords.secret.anchor, offset: passwords.secret.offset, side: 0 };
                    field_themed(canvas, &masked, control.rect.tuple(), focused, palette);
                }
                _ => password_button(canvas, &control, focused, hovered, pressed, palette),
            }
        }
        let content = self.password_content_height();
        if content > body.h {
            clip(canvas, entire);
            let thumb = (body.h * body.h / content).clamp(8.min(body.h), body.h);
            let offset = (body.h - thumb) * panel.scroll.clamp(0, content - body.h) / (content - body.h);
            ui::rounded_rect(canvas, (body.x + body.w + 7, body.y, 3, body.h), 1.5, palette.border);
            ui::rounded_rect(canvas, (body.x + body.w + 7, body.y + offset, 3, thumb), 1.5, palette.accent);
        }
        canvas.set_clip(None);
    }

    fn paint_password_list(&self, canvas: &mut Canvas, body: Rect, panel: &BrowserPanel,
        passwords: &PasswordPanel, palette: ui::Palette) {
        let list = self.password_list_rect();
        let detail = self.password_detail_rect();
        for card in [list, detail] {
            ui::rounded_rect(canvas, card.tuple(), 12.0, palette.panel);
            ui::rounded_border(canvas, card.tuple(), 12.0, 1.0, palette.border);
        }
        let ids = self.password_ids();
        let visible = self.password_visible_rows();
        let end = (panel.first + visible).min(ids.len());
        let range = if ids.is_empty() { "0".to_owned() }
            else { format!("{}-{} / {}", panel.first + 1, end, ids.len()) };
        let range_width = canvas.text_width(&range, 1);
        text_line(canvas, "Saved passwords", list.x + 14, list.y + 13,
            list.w - range_width - 44, 1, palette.muted);
        canvas.text(list.x + list.w - 14 - range_width, list.y + 13, &range, 1, palette.muted);
        if ids.is_empty() {
            let available = self.password_store.is_some();
            ui::icon(canvas, Icon::Key, list.x + 18, list.y + 54, 28, palette.muted, palette.accent);
            let message = if !available { "Passwords unavailable" }
                else if passwords.query.chars.is_empty() { "No saved passwords yet" } else { "No matching passwords" };
            text_line(canvas, message, list.x + 18, list.y + 100, list.w - 36, 1, palette.foreground);
            text_line(canvas, if !available { "Try Reload after resolving the message." }
                else if passwords.query.chars.is_empty() { "Choose Add password to get started." }
                else { "Try a different website or username." }, list.x + 18, list.y + 124, list.w - 36, 1, palette.muted);
        }
        for control in self.password_controls(body, panel) {
            let Action::Password(Command::Row(id)) = control.action else { continue; };
            let Some(entry) = self.password_store.as_ref().and_then(|store| store.record(id)) else { continue; };
            let rect = control.rect;
            let selected = passwords.selected == Some(id);
            let focused = panel.focus == control.action;
            let hovered = panel.hover == Some(control.action);
            if selected || hovered {
                ui::rounded_rect(canvas, rect.tuple(), 8.0, if selected { palette.selected } else { palette.panel_alt });
            }
            if focused { ui::rounded_border(canvas, rect.tuple(), 8.0, 1.5, palette.accent); }
            if selected { ui::rounded_rect(canvas, (rect.x + 1, rect.y + 10, 3, rect.h - 20), 1.5, palette.accent); }
            ui::rounded_rect(canvas, (rect.x + 10, rect.y + 12, 28, 28), 8.0, palette.panel_alt);
            ui::icon(canvas, Icon::Key, rect.x + 15, rect.y + 17, 18, palette.foreground, palette.accent);
            let name = entry.origin.strip_prefix("https://").or_else(|| entry.origin.strip_prefix("http://")).unwrap_or(&entry.origin);
            text_line(canvas, name, rect.x + 48, rect.y + 11, rect.w - 60, 2, palette.foreground);
            text_line(canvas, if entry.username.is_empty() { "No username" } else { &entry.username },
                rect.x + 48, rect.y + 34, rect.w - 60, 1, palette.muted);
        }
        if ids.len() > visible {
            let track = list.h - LIST_HEADER - 12;
            let thumb = (track * visible as i32 / ids.len() as i32).max(10);
            let offset = (track - thumb) * panel.first.min(ids.len() - visible) as i32 / (ids.len() - visible) as i32;
            ui::rounded_rect(canvas, (list.x + list.w - 5, list.y + LIST_HEADER + offset, 2, thumb), 1.0, palette.accent);
        }
        let Some(entry) = self.password_selected() else {
            ui::icon(canvas, Icon::Key, detail.x + 22, detail.y + 28, 36, palette.muted, palette.accent);
            text_line(canvas, "Choose a saved password", detail.x + 22, detail.y + 88, detail.w - 44, 2, palette.foreground);
            message_lines(canvas, "Select a website to see its details. Viewing or copying a password requires system verification.",
                Rect { x: detail.x + 22, y: detail.y + 124, w: (detail.w - 44).max(0), h: 64 }, 4, palette.muted);
            return;
        };
        let x = detail.x + 16;
        let width = (detail.w - 32).max(0);
        text_line(canvas, "Website", x, detail.y + 20, width, 1, palette.muted);
        text_line(canvas, &entry.origin, x, detail.y + 42, width, 1, palette.foreground);
        text_line(canvas, "Username", x, detail.y + 76, width, 1, palette.muted);
        text_line(canvas, if entry.username.is_empty() { "No username" } else { &entry.username },
            x, detail.y + 98, width, 2, palette.foreground);
        text_line(canvas, "Password", x, detail.y + 136, width, 1, palette.muted);
        let secret = Rect { x, y: detail.y + 156, w: width, h: 42 };
        ui::rounded_rect(canvas, secret.tuple(), 7.0, palette.panel_alt);
        ui::rounded_border(canvas, secret.tuple(), 7.0, 1.0, palette.border);
        let revealed = self.password_revealed_text();
        clip(canvas, intersection(body, Rect { x: secret.x + 10, y: secret.y + 8,
            w: (secret.w - 20).max(0), h: 26 }));
        if let Some(text) = revealed {
            revealed_password_text(canvas, text, secret.x + 10, secret.y + 14, palette.foreground);
        } else {
            canvas.text(secret.x + 10, secret.y + 14, "************", 2, palette.foreground);
        }
        clip(canvas, body);
        text_line(canvas, if revealed.is_some() { "Visible for up to 30 seconds." }
            else { "Hidden until you verify your identity." }, x, detail.y + 213, width, 1, palette.muted);
    }
}

fn password_button(canvas: &mut Canvas, control: &Control, focused: bool, hovered: bool,
    pressed: bool, palette: ui::Palette) {
    let Action::Password(command) = control.action else { return; };
    let primary = matches!(command, Command::Add | Command::Save | Command::Fill);
    let destructive = matches!(command, Command::Delete | Command::ConfirmDelete);
    let (background, foreground) = if !control.enabled { (palette.panel_alt, palette.muted) }
        else if pressed { (if destructive { palette.error } else { palette.chrome_pressed }, palette.chrome_text) }
        else if primary { (if hovered { palette.chrome_hover } else { palette.chrome }, palette.chrome_text) }
        else if destructive { (if hovered { palette.selected } else { palette.panel_alt }, palette.error) }
        else { (if hovered { palette.selected } else { palette.panel_alt }, palette.foreground) };
    ui::rounded_rect(canvas, control.rect.tuple(), 7.0, background);
    ui::rounded_border(canvas, control.rect.tuple(), 7.0, if focused { 2.0 } else { 1.0 },
        if focused { palette.accent } else if destructive && hovered { palette.error } else { palette.border });
    let scale = if canvas.text_width(control.label, 2) + 16 <= control.rect.w { 2 } else { 1 };
    let icon = match command {
        Command::Add => Some(Icon::Plus), Command::Save => Some(Icon::Check),
        Command::Reload => Some(Icon::Refresh), Command::Reveal => Some(Icon::Key),
        Command::Fill => Some(Icon::Forward), Command::Delete | Command::ConfirmDelete => Some(Icon::Trash),
        _ => None,
    }.filter(|_| canvas.text_width(control.label, scale) + 44 <= control.rect.w);
    let icon_width = if icon.is_some() { 24 } else { 0 };
    let label = canvas.fit_text(control.label, (control.rect.w - icon_width - 16).max(0), scale);
    let text_width = canvas.text_width(&label, scale) + icon_width;
    let left = control.rect.x + (control.rect.w - text_width) / 2;
    if let Some(icon) = icon {
        ui::icon(canvas, icon, left, control.rect.y + (control.rect.h - 18) / 2, 18, foreground,
            if control.enabled { palette.accent } else { palette.muted });
    }
    canvas.text(left + icon_width, control.rect.y + (control.rect.h - 7 * scale) / 2, &label, scale, foreground);
}
