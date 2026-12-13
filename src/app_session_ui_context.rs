//! Typed browser context menus share the tab/document lifetime guards used by
//! link activation. Native popup IDs do not carry page or clipboard authority.
use super::*;
use crate::app::context_menu::{PageCommand, PageContext};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ContextCommand {
    OpenNewTab, OpenNewWindow, CopyLinkAddress, Page(PageCommand),
}

pub(crate) struct ContextMenuOrigin { source: LinkContextOrigin, loading: bool }

pub(crate) enum ContextMenu {
    Link(LinkContext),
    Page(PageMenuContext),
}

pub(crate) struct PageMenuContext {
    window: WindowId, tab: TabId, token: Token, scope: Rc<()>, page: PageContext,
}

impl ContextMenu {
    pub(crate) fn entries(&self) -> Vec<(ContextCommand, &'static str, bool)> {
        match self {
            Self::Link(_) => vec![
                (ContextCommand::OpenNewTab, "Open in new tab", true),
                (ContextCommand::OpenNewWindow, "Open in new window", true),
                (ContextCommand::CopyLinkAddress, "Copy link address", true),
            ],
            Self::Page(PageMenuContext { page, .. }) => page.entries().into_iter().map(|(command, enabled)| {
                let label = match command {
                    PageCommand::Back => "Back", PageCommand::Forward => "Forward",
                    PageCommand::Reload => "Reload", PageCommand::Stop => "Stop",
                    PageCommand::ViewSource => "View source",
                };
                (ContextCommand::Page(command), label, enabled)
            }).collect(),
        }
    }
}

impl SessionUi {
    pub(crate) fn context_menu_origin(&mut self, session: &mut Session, window: WindowId)
        -> Result<Option<ContextMenuOrigin>, String> {
        let Some(tab) = session.active(window)? else { return Ok(None); };
        // Cancellation/activation may enqueue a hover or presentation command.
        // That browser-owned preparation must not make an idle page show Stop.
        let loading = session.observe_tab(tab, |app| app.is_navigation_loading())?;
        self.pointer_cancel(session, window)?;
        Ok(self.link_context_origin(session, window)?.map(|source| ContextMenuOrigin { source, loading }))
    }

    pub(crate) fn context_menu_from_origin(&mut self, session: &mut Session, origin: ContextMenuOrigin,
        x: i32, y: i32) -> Result<Option<ContextMenu>, String> {
        let ContextMenuOrigin { source, loading } = origin;
        let LinkContextOrigin { window, tab, token, scope, anchor } = source;
        if !self.context_owner_valid(session, window, tab, &token, &scope)
            || x < 0 || x >= token.width || y < STRIP_HEIGHT || y >= token.height {
            return Ok(None);
        }
        if let Some(link) = session.observe_tab(tab, |app| app.anchor_context_from_origin(anchor.clone(), x, y - STRIP_HEIGHT))? {
            return Ok(Some(ContextMenu::Link(LinkContext { window, tab, token, scope, anchor: link })));
        }
        let Some(page) = session.observe_tab(tab, |app| app.page_context_from_origin(anchor, x, y - STRIP_HEIGHT, loading))? else {
            return Ok(None);
        };
        Ok(Some(ContextMenu::Page(PageMenuContext { window, tab, token, scope, page })))
    }

    fn context_owner_valid(&self, session: &Session, window: WindowId, tab: TabId, token: &Token, scope: &Rc<()>) -> bool {
        let Ok(index) = self.index(window) else { return false; };
        self.geometry(session, window).is_ok_and(|geometry| geometry.token == *token)
            && Rc::ptr_eq(scope, &self.windows[index].menu_scope)
            && session.active(window).ok().flatten() == Some(tab)
    }

    pub(crate) fn run_context_menu(&mut self, session: &mut Session, context: ContextMenu, command: ContextCommand)
        -> Result<Outcome, String> {
        match (context, command) {
            (ContextMenu::Link(context), ContextCommand::OpenNewTab) => {
                if !self.context_owner_valid(session, context.window, context.tab, &context.token, &context.scope) {
                    return Ok(Outcome::default());
                }
                let focus = session.profile.snapshot()?.data().settings.new_tab_focus;
                let disposition = if focus == crate::profile::NewTabFocus::Foreground {
                    LinkDisposition::ForegroundTab
                } else { LinkDisposition::BackgroundTab };
                self.open_link_context(session, context, disposition)
            },
            (ContextMenu::Link(context), ContextCommand::OpenNewWindow) =>
                self.open_link_context(session, context, LinkDisposition::NewWindow),
            (ContextMenu::Link(context), ContextCommand::CopyLinkAddress) => {
                let LinkContext { window, tab, token, scope, anchor } = context;
                if !self.context_owner_valid(session, window, tab, &token, &scope) { return Ok(Outcome::default()); }
                self.invalidate_link_context(window);
                let request = session.with_tab(tab, |app| {
                    let address = app.anchor_context_address(&anchor)?;
                    app.invalidate_platform_requests();
                    Self::route(window, tab, app, PlatformAction::Copy(address))
                })?;
                Ok(Outcome { request, ..Outcome::default() })
            },
            (ContextMenu::Page(PageMenuContext { window, tab, token, scope, page }), ContextCommand::Page(command)) => {
                if !self.context_owner_valid(session, window, tab, &token, &scope) { return Ok(Outcome::default()); }
                self.invalidate_link_context(window);
                let repaint = session.with_tab(tab, |app| app.run_page_context(page, command))?;
                Ok(Outcome { repaint, ..Outcome::default() })
            },
            _ => Ok(Outcome::default()),
        }
    }
}

#[cfg(test)]
#[path = "app_session_ui_context_tests.rs"]
mod tests;
