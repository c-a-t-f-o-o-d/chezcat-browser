//! Insertion modes outside the body: document structure, tables, templates,
//! framesets and the end of the input.
use super::*;

fn metadata(name: &str) -> bool {
    matches!(name, "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script" | "style" | "template" | "title")
}

fn table_part(name: &str) -> bool {
    table_section(name) || matches!(name, "caption" | "col" | "colgroup" | "td" | "th" | "tr")
}

fn hidden(tag: &Tag) -> bool {
    tag.attrs.iter().any(|(name, value)| name == "type" && value.eq_ignore_ascii_case("hidden"))
}

impl Builder<'_> {
    pub(super) fn reset_mode(&mut self) {
        for at in (0..self.stack.len()).rev() {
            let last = at == 0;
            let name = match self.options.context {
                Some(context) if last => context.html_name(),
                _ => self.html(self.stack[at]),
            };
            self.mode = match name {
                "td" | "th" if !last => Mode::InCell,
                "tr" => Mode::InRow,
                "tbody" | "thead" | "tfoot" => Mode::InTableBody,
                "caption" => Mode::InCaption,
                "colgroup" => Mode::InColumnGroup,
                "table" => Mode::InTable,
                "template" => self.templates.last().copied().unwrap_or(Mode::InBody),
                "head" if !last => Mode::InHead,
                "body" => Mode::InBody,
                "frameset" => Mode::InFrameset,
                "html" if self.head.is_none() => Mode::BeforeHead,
                "html" => Mode::AfterHead,
                _ if last => Mode::InBody,
                _ => continue,
            };
            return;
        }
    }

    /// The "anything else" steps of the modes before the body.
    pub(super) fn leave_early_mode(&mut self) -> Result<(), String> {
        match self.mode {
            Mode::Initial => {
                self.error("missing-doctype")?;
                self.doc.set_mode(DocumentMode::Quirks);
                self.mode = Mode::BeforeHtml;
            }
            Mode::BeforeHtml => { self.insert_root(&mut Tag::bare("html"))?; self.mode = Mode::BeforeHead; }
            Mode::BeforeHead => { self.head = Some(self.insert_named("head")?); self.mode = Mode::InHead; }
            Mode::InHead => { self.pop(); self.mode = Mode::AfterHead; }
            Mode::InHeadNoscript => {
                self.error("unexpected-content-in-head-noscript")?;
                self.pop();
                self.mode = Mode::InHead;
            }
            Mode::AfterHead => { self.insert_named("body")?; self.frameset_ok = true; self.mode = Mode::InBody; }
            _ => {}
        }
        Ok(())
    }

    /// Process a start tag by the rules for HTML content.
    pub(super) fn start(&mut self, tag: &mut Tag) -> Result<(), String> {
        while self.start_in(self.mode, tag)? {}
        Ok(())
    }

    /// Process an end tag by the rules for HTML content.
    pub(super) fn end(&mut self, name: &str) -> Result<(), String> {
        while self.end_in(self.mode, name)? {}
        Ok(())
    }

    fn ignore(&mut self, code: &'static str) -> Result<bool, String> { self.error(code)?; Ok(false) }

    /// Apply one mode's rules. True asks for the token to be processed again.
    fn start_in(&mut self, mode: Mode, tag: &mut Tag) -> Result<bool, String> {
        let name = tag.name.as_str();
        match mode {
            Mode::Initial => self.leave_early_mode()?,
            Mode::BeforeHtml if name == "html" => { self.insert_root(tag)?; self.mode = Mode::BeforeHead; return Ok(false); }
            Mode::BeforeHtml => self.leave_early_mode()?,
            Mode::BeforeHead => match name {
                "html" => return self.start_in_body(tag),
                "head" => { self.head = Some(self.insert(tag)?); self.mode = Mode::InHead; return Ok(false); }
                _ => self.leave_early_mode()?,
            },
            Mode::InHead => return self.start_in_head(tag),
            Mode::InHeadNoscript => match name {
                "html" => return self.start_in_body(tag),
                "basefont" | "bgsound" | "link" | "meta" | "noframes" | "style" => return self.start_in_head(tag),
                "head" | "noscript" => return self.ignore("unexpected-start-tag"),
                _ => self.leave_early_mode()?,
            },
            Mode::AfterHead => match name {
                "html" => return self.start_in_body(tag),
                "body" => { self.insert(tag)?; self.frameset_ok = false; self.mode = Mode::InBody; return Ok(false); }
                "frameset" => { self.insert(tag)?; self.mode = Mode::InFrameset; return Ok(false); }
                "head" => return self.ignore("unexpected-start-tag"),
                _ if metadata(name) => {
                    self.error("metadata-after-head")?;
                    let head = self.head.ok_or("Missing HTML head element.")?;
                    self.push_open(head)?;
                    let again = self.start_in_head(tag)?;
                    if let Some(at) = self.stack.iter().rposition(|&node| node == head) { self.stack.remove(at); }
                    return Ok(again);
                }
                _ => self.leave_early_mode()?,
            },
            Mode::InBody | Mode::Text => return self.start_in_body(tag),
            Mode::InTable | Mode::InTableText => return self.start_in_table(tag),
            Mode::InCaption => {
                if !table_part(name) { return self.start_in_body(tag); }
                return self.close_caption();
            }
            Mode::InColumnGroup => match name {
                "html" => return self.start_in_body(tag),
                "col" => { self.insert_void(tag)?; return Ok(false); }
                "template" => return self.start_in_head(tag),
                _ => return self.close_column_group(),
            },
            Mode::InTableBody => match name {
                "tr" => { self.clear_to(table_section); self.insert(tag)?; self.mode = Mode::InRow; return Ok(false); }
                "th" | "td" => {
                    self.error("cell-without-row")?;
                    self.clear_to(table_section);
                    self.insert_named("tr")?;
                    self.mode = Mode::InRow;
                }
                "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead" => return self.close_table_body(),
                _ => return self.start_in_table(tag),
            },
            Mode::InRow => match name {
                "th" | "td" => {
                    self.clear_to(|name| name == "tr");
                    self.insert(tag)?;
                    self.mode = Mode::InCell;
                    self.formatting.mark()?;
                    return Ok(false);
                }
                _ if table_part(name) => return self.close_row(),
                _ => return self.start_in_table(tag),
            },
            Mode::InCell => {
                if !table_part(name) { return self.start_in_body(tag); }
                // Only a fragment that starts in the cell itself has no open cell.
                if !self.in_scope_where(Scope::Table, |_, name| matches!(name, "td" | "th")) { return self.ignore("unexpected-start-tag"); }
                self.close_cell()?;
            }
            Mode::InTemplate => {
                if metadata(name) { return self.start_in_head(tag); }
                self.mode = match name {
                    "caption" | "colgroup" | "tbody" | "tfoot" | "thead" => Mode::InTable,
                    "col" => Mode::InColumnGroup,
                    "tr" => Mode::InTableBody,
                    "td" | "th" => Mode::InRow,
                    _ => Mode::InBody,
                };
                if let Some(template) = self.templates.last_mut() { *template = self.mode; }
            }
            Mode::AfterBody | Mode::AfterAfterBody => {
                if name == "html" { return self.start_in_body(tag); }
                self.error("content-after-body")?;
                self.mode = Mode::InBody;
            }
            Mode::InFrameset => match name {
                "html" => return self.start_in_body(tag),
                "frameset" => { self.insert(tag)?; return Ok(false); }
                "frame" => { self.insert_void(tag)?; return Ok(false); }
                "noframes" => return self.start_in_head(tag),
                _ => return self.ignore("unexpected-start-tag-in-frameset"),
            },
            Mode::AfterFrameset | Mode::AfterAfterFrameset => match name {
                "html" => return self.start_in_body(tag),
                "noframes" => return self.start_in_head(tag),
                _ => return self.ignore("unexpected-start-tag-after-frameset"),
            },
        }
        Ok(true)
    }

    fn end_in(&mut self, mode: Mode, name: &str) -> Result<bool, String> {
        match mode {
            Mode::Initial => self.leave_early_mode()?,
            Mode::BeforeHtml | Mode::BeforeHead => {
                if !matches!(name, "head" | "body" | "html" | "br") { return self.ignore("unexpected-end-tag"); }
                self.leave_early_mode()?;
            }
            Mode::InHead => match name {
                "head" => { self.pop(); self.mode = Mode::AfterHead; return Ok(false); }
                "body" | "html" | "br" => self.leave_early_mode()?,
                "template" => return self.end_template(),
                _ => return self.ignore("unexpected-end-tag"),
            },
            Mode::InHeadNoscript => match name {
                "noscript" => { self.pop(); self.mode = Mode::InHead; return Ok(false); }
                "br" => self.leave_early_mode()?,
                _ => return self.ignore("unexpected-end-tag"),
            },
            Mode::AfterHead => match name {
                "template" => return self.end_template(),
                "body" | "html" | "br" => self.leave_early_mode()?,
                _ => return self.ignore("unexpected-end-tag"),
            },
            Mode::InBody => return self.end_in_body(name),
            Mode::Text => {
                let node = self.current();
                self.close_text()?;
                self.end_script(node)?;
                return Ok(false);
            }
            Mode::InTable | Mode::InTableText => return self.end_in_table(name),
            Mode::InCaption => match name {
                "caption" => { self.close_caption()?; return Ok(false); }
                "table" => return self.close_caption(),
                "body" | "html" => return self.ignore("unexpected-end-tag"),
                _ if table_part(name) => return self.ignore("unexpected-end-tag"),
                _ => return self.end_in_body(name),
            },
            Mode::InColumnGroup => match name {
                "colgroup" => { self.close_column_group()?; return Ok(false); }
                "col" => return self.ignore("unexpected-end-tag"),
                "template" => return self.end_template(),
                _ => return self.close_column_group(),
            },
            Mode::InTableBody => match name {
                "tbody" | "tfoot" | "thead" => {
                    if !self.in_scope(Scope::Table, name) { return self.ignore("unexpected-end-tag"); }
                    self.close_table_body()?;
                    return Ok(false);
                }
                "table" => return self.close_table_body(),
                "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th" | "tr" => return self.ignore("unexpected-end-tag"),
                _ => return self.end_in_table(name),
            },
            Mode::InRow => match name {
                "tr" => { self.close_row()?; return Ok(false); }
                "table" => return self.close_row(),
                "tbody" | "tfoot" | "thead" => {
                    if !self.in_scope(Scope::Table, name) { return self.ignore("unexpected-end-tag"); }
                    if !self.in_scope(Scope::Table, "tr") { return Ok(false); }
                    return self.close_row();
                }
                "body" | "caption" | "col" | "colgroup" | "html" | "td" | "th" => return self.ignore("unexpected-end-tag"),
                _ => return self.end_in_table(name),
            },
            Mode::InCell => match name {
                "td" | "th" => {
                    if !self.in_scope(Scope::Table, name) { return self.ignore("unexpected-end-tag"); }
                    self.close_named(name, "")?;
                    self.formatting.clear_to_marker();
                    self.mode = Mode::InRow;
                    return Ok(false);
                }
                "body" | "caption" | "col" | "colgroup" | "html" => return self.ignore("unexpected-end-tag"),
                "table" | "tbody" | "tfoot" | "thead" | "tr" => {
                    if !self.in_scope(Scope::Table, name) { return self.ignore("unexpected-end-tag"); }
                    self.close_cell()?;
                }
                _ => return self.end_in_body(name),
            },
            Mode::InTemplate => {
                if name == "template" { return self.end_template(); }
                return self.ignore("unexpected-end-tag");
            }
            Mode::AfterBody if name == "html" => {
                if self.options.context.is_some() { return self.ignore("unexpected-end-tag"); }
                self.mode = Mode::AfterAfterBody;
                return Ok(false);
            }
            Mode::AfterBody | Mode::AfterAfterBody => { self.error("content-after-body")?; self.mode = Mode::InBody; }
            Mode::InFrameset => {
                if name != "frameset" { return self.ignore("unexpected-end-tag-in-frameset"); }
                if self.stack.len() == 1 { return self.ignore("unexpected-end-tag"); }
                self.pop();
                if self.options.context.is_none() && self.current_html() != "frameset" { self.mode = Mode::AfterFrameset; }
                return Ok(false);
            }
            Mode::AfterFrameset if name == "html" => { self.mode = Mode::AfterAfterFrameset; return Ok(false); }
            Mode::AfterFrameset | Mode::AfterAfterFrameset => return self.ignore("unexpected-end-tag-after-frameset"),
        }
        Ok(true)
    }

    pub(super) fn start_in_head(&mut self, tag: &mut Tag) -> Result<bool, String> {
        match tag.name.as_str() {
            "html" => return self.start_in_body(tag),
            "base" | "basefont" | "bgsound" | "link" | "meta" => self.insert_void(tag)?,
            "title" => self.open_text(tag, tokenizer::State::Rcdata)?,
            "noframes" | "style" => self.open_text(tag, tokenizer::State::Rawtext)?,
            "noscript" if self.options.scripting => self.open_text(tag, tokenizer::State::Rawtext)?,
            "noscript" => { self.insert(tag)?; self.mode = Mode::InHeadNoscript; }
            "script" => self.open_text(tag, tokenizer::State::Script)?,
            "template" => {
                self.insert(tag)?;
                self.formatting.mark()?;
                self.frameset_ok = false;
                self.mode = Mode::InTemplate;
                self.templates.try_reserve(1).map_err(|_| "Cannot reserve HTML template mode.")?;
                self.templates.push(Mode::InTemplate);
            }
            "head" => return self.ignore("unexpected-start-tag"),
            _ => { self.pop(); self.mode = Mode::AfterHead; return Ok(true); }
        }
        Ok(false)
    }

    /// Insert an element whose content the tokenizer reads as text.
    pub(super) fn open_text(&mut self, tag: &mut Tag, state: tokenizer::State) -> Result<(), String> {
        self.insert(tag)?;
        self.tokenizer.set_state(state);
        self.original = self.mode;
        self.mode = Mode::Text;
        Ok(())
    }

    fn close_text(&mut self) -> Result<(), String> {
        let node = self.current();
        if self.html(node) == "title" && !self.titled && !self.in_template()? {
            self.titled = true;
            let title = title_text(&self.doc, node);
            self.doc.set_title(title);
        }
        self.pop();
        self.mode = self.original;
        Ok(())
    }

    pub(super) fn end_template(&mut self) -> Result<bool, String> {
        if !self.template_open()? { return self.ignore("unexpected-end-tag"); }
        while (implied_end(self.current_html()) || table_section(self.current_html())
            || matches!(self.current_html(), "caption" | "colgroup" | "td" | "th" | "tr")) && self.pop() {}
        if self.current_html() != "template" { self.error("end-tag-with-open-elements")?; }
        self.leave_template();
        Ok(false)
    }

    fn leave_template(&mut self) {
        self.pop_until_name("template");
        self.formatting.clear_to_marker();
        self.templates.pop();
        self.reset_mode();
    }

    // Tables

    fn start_in_table(&mut self, tag: &mut Tag) -> Result<bool, String> {
        let table = |name: &str| name == "table";
        match tag.name.as_str() {
            "caption" => {
                self.clear_to(table);
                self.formatting.mark()?;
                self.insert(tag)?;
                self.mode = Mode::InCaption;
            }
            "colgroup" => { self.clear_to(table); self.insert(tag)?; self.mode = Mode::InColumnGroup; }
            "col" => { self.clear_to(table); self.insert_named("colgroup")?; self.mode = Mode::InColumnGroup; return Ok(true); }
            "tbody" | "tfoot" | "thead" => { self.clear_to(table); self.insert(tag)?; self.mode = Mode::InTableBody; }
            "td" | "th" | "tr" => { self.clear_to(table); self.insert_named("tbody")?; self.mode = Mode::InTableBody; return Ok(true); }
            "table" => {
                self.error("nested-table-start-tag")?;
                if !self.in_scope(Scope::Table, "table") { return Ok(false); }
                self.pop_until_name("table");
                self.reset_mode();
                return Ok(true);
            }
            "style" | "script" | "template" => return self.start_in_head(tag),
            "input" if hidden(tag) => { self.error("hidden-input-in-table")?; self.insert_void(tag)?; }
            "form" => {
                self.error("form-in-table")?;
                let template = self.in_template()?;
                if self.form.is_some() && !template { return Ok(false); }
                let node = self.insert(tag)?;
                if !template { self.form = Some(node); }
                self.pop();
            }
            _ => {
                self.error("unexpected-start-tag-in-table")?;
                return self.fostered(|builder| builder.start_in_body(tag));
            }
        }
        Ok(false)
    }

    fn end_in_table(&mut self, name: &str) -> Result<bool, String> {
        match name {
            "table" => {
                if !self.in_scope(Scope::Table, "table") { return self.ignore("unexpected-end-tag"); }
                self.pop_until_name("table");
                self.reset_mode();
                Ok(false)
            }
            "body" | "html" => self.ignore("unexpected-end-tag"),
            "template" => self.end_template(),
            _ if table_part(name) => self.ignore("unexpected-end-tag"),
            _ => {
                self.error("unexpected-end-tag-in-table")?;
                self.fostered(|builder| builder.end_in_body(name))
            }
        }
    }

    fn close_caption(&mut self) -> Result<bool, String> {
        if !self.in_scope(Scope::Table, "caption") { return self.ignore("unexpected-table-tag-in-caption"); }
        self.close_named("caption", "")?;
        self.formatting.clear_to_marker();
        self.mode = Mode::InTable;
        Ok(true)
    }

    fn close_column_group(&mut self) -> Result<bool, String> {
        if self.current_html() != "colgroup" { return self.ignore("unexpected-tag-in-column-group"); }
        self.pop();
        self.mode = Mode::InTable;
        Ok(true)
    }

    fn close_table_body(&mut self) -> Result<bool, String> {
        if !self.in_scope_where(Scope::Table, |_, name| table_section(name)) { return self.ignore("unexpected-table-tag"); }
        self.clear_to(table_section);
        self.pop();
        self.mode = Mode::InTable;
        Ok(true)
    }

    fn close_row(&mut self) -> Result<bool, String> {
        if !self.in_scope(Scope::Table, "tr") { return self.ignore("unexpected-table-tag"); }
        self.clear_to(|name| name == "tr");
        self.pop();
        self.mode = Mode::InTableBody;
        Ok(true)
    }

    fn close_cell(&mut self) -> Result<(), String> {
        self.generate_implied("");
        if !matches!(self.current_html(), "td" | "th") { self.error("end-tag-with-open-elements")?; }
        self.pop_until(|name| matches!(name, "td" | "th"));
        self.formatting.clear_to_marker();
        self.mode = Mode::InRow;
        Ok(())
    }

    // End of input

    pub(super) fn end_of_file(&mut self) -> Result<(), String> {
        loop {
            match self.mode {
                Mode::Text => { self.error("eof-in-text")?; self.cut_script(); self.close_text()?; }
                Mode::InTableText => self.flush_table_text()?,
                Mode::Initial | Mode::BeforeHtml | Mode::BeforeHead | Mode::InHead | Mode::InHeadNoscript | Mode::AfterHead => self.leave_early_mode()?,
                Mode::AfterBody | Mode::AfterFrameset | Mode::AfterAfterBody | Mode::AfterAfterFrameset => return Ok(()),
                Mode::InFrameset => {
                    if self.stack.len() > 1 { self.error("eof-in-frameset")?; }
                    return Ok(());
                }
                _ if !self.templates.is_empty() => {
                    if !self.template_open()? { return Ok(()); }
                    self.error("eof-in-template")?;
                    self.leave_template();
                }
                _ => {
                    if self.stack.iter().any(|&node| !may_stay_open(self.html(node))) { self.error("eof-with-open-elements")?; }
                    return Ok(());
                }
            }
        }
    }
}
