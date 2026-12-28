//! The "in body" insertion mode, which most other modes fall back to.
use super::*;

impl Builder<'_> {
    pub(super) fn start_in_body(&mut self, tag: &mut Tag) -> Result<bool, String> {
        match tag.name.as_str() {
            "html" => {
                self.error("unexpected-start-tag")?;
                // A fragment's html element is never part of the result.
                if self.options.context.is_some() || self.template_open()? { return Ok(false); }
                let node = self.stack[0];
                self.merge(node, tag)?;
            }
            "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script" | "style" | "template" | "title" => return self.start_in_head(tag),
            "body" => {
                self.error("unexpected-start-tag")?;
                let Some(&body) = self.stack.get(1).filter(|&&node| self.html(node) == "body") else { return Ok(false) };
                if self.template_open()? { return Ok(false); }
                self.frameset_ok = false;
                self.merge(body, tag)?;
            }
            "frameset" => {
                self.error("unexpected-start-tag")?;
                let Some(&body) = self.stack.get(1).filter(|&&node| self.html(node) == "body") else { return Ok(false) };
                if !self.frameset_ok { return Ok(false); }
                self.doc.remove(body)?;
                self.dropped = true;
                self.stack.truncate(1);
                self.insert(tag)?;
                self.mode = Mode::InFrameset;
            }
            "address" | "article" | "aside" | "blockquote" | "center" | "details" | "dialog" | "dir" | "div" | "dl" | "fieldset"
            | "figcaption" | "figure" | "footer" | "header" | "hgroup" | "main" | "menu" | "nav" | "ol" | "p" | "search"
            | "section" | "summary" | "ul" => { self.close_open_paragraph()?; self.insert(tag)?; }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.close_open_paragraph()?;
                if heading(self.current_html()) { self.error("nested-heading-start-tag")?; self.pop(); }
                self.insert(tag)?;
            }
            "pre" | "listing" => {
                self.close_open_paragraph()?;
                self.insert(tag)?;
                self.skip_line_feed = true;
                self.frameset_ok = false;
            }
            "form" => {
                let template = self.in_template()?;
                if self.form.is_some() && !template { self.error("nested-form-start-tag")?; return Ok(false); }
                self.close_open_paragraph()?;
                let node = self.insert(tag)?;
                if !template { self.form = Some(node); }
            }
            "li" => { self.close_prior_item(&["li"])?; self.insert(tag)?; }
            "dd" | "dt" => { self.close_prior_item(&["dd", "dt"])?; self.insert(tag)?; }
            "plaintext" => {
                self.close_open_paragraph()?;
                self.insert(tag)?;
                self.tokenizer.set_state(tokenizer::State::Plaintext);
            }
            "button" => {
                if self.in_scope(Scope::Element, "button") {
                    self.error("nested-button-start-tag")?;
                    self.generate_implied("");
                    self.pop_until_name("button");
                }
                self.reconstruct_formatting()?;
                self.insert(tag)?;
                self.frameset_ok = false;
            }
            "a" => {
                if let Some(link) = self.active_formatting("a") {
                    self.error("nested-link-start-tag")?;
                    self.adopt("a")?;
                    self.formatting.remove(link);
                    self.remove_open(link);
                }
                self.insert_formatting(tag)?;
            }
            "b" | "big" | "code" | "em" | "font" | "i" | "s" | "small" | "strike" | "strong" | "tt" | "u" => self.insert_formatting(tag)?,
            "nobr" => {
                self.reconstruct_formatting()?;
                if self.in_scope(Scope::Element, "nobr") {
                    self.error("nested-nobr-start-tag")?;
                    self.adopt("nobr")?;
                }
                self.insert_formatting(tag)?;
            }
            "applet" | "marquee" | "object" => {
                self.reconstruct_formatting()?;
                self.insert(tag)?;
                self.formatting.mark()?;
                self.frameset_ok = false;
            }
            "table" => {
                if self.doc.mode != DocumentMode::Quirks { self.close_open_paragraph()?; }
                self.insert(tag)?;
                self.frameset_ok = false;
                self.mode = Mode::InTable;
            }
            "area" | "br" | "embed" | "img" | "keygen" | "wbr" => self.insert_content_void(tag)?,
            "input" => {
                if self.context_is("select") { self.error("input-in-select")?; return Ok(false); }
                if self.in_scope(Scope::Element, "select") { self.error("input-in-select")?; self.pop_until_name("select"); }
                let hidden = tag.attrs.iter().any(|(name, value)| name == "type" && value.eq_ignore_ascii_case("hidden"));
                self.reconstruct_formatting()?;
                self.insert_void(tag)?;
                self.frameset_ok &= hidden;
            }
            "param" | "source" | "track" => self.insert_void(tag)?,
            "hr" => {
                self.close_open_paragraph()?;
                if self.in_scope(Scope::Element, "select") {
                    self.generate_implied("");
                    if self.option_in_scope(true) { self.error("open-option-before-separator")?; }
                }
                self.insert_void(tag)?;
                self.frameset_ok = false;
            }
            "image" => {
                self.error("image-start-tag")?;
                tag.name = "img".into();
                self.insert_content_void(tag)?;
            }
            "textarea" => {
                self.open_text(tag, tokenizer::State::Rcdata)?;
                self.skip_line_feed = true;
                self.frameset_ok = false;
            }
            "xmp" => {
                self.close_open_paragraph()?;
                self.reconstruct_formatting()?;
                self.frameset_ok = false;
                self.open_text(tag, tokenizer::State::Rawtext)?;
            }
            "iframe" => { self.frameset_ok = false; self.open_text(tag, tokenizer::State::Rawtext)?; }
            "noembed" => self.open_text(tag, tokenizer::State::Rawtext)?,
            "noscript" if self.options.scripting => self.open_text(tag, tokenizer::State::Rawtext)?,
            "select" => {
                if self.context_is("select") { self.error("nested-select-start-tag")?; return Ok(false); }
                if self.in_scope(Scope::Element, "select") {
                    self.error("nested-select-start-tag")?;
                    self.pop_until_name("select");
                    return Ok(false);
                }
                self.reconstruct_formatting()?;
                self.insert(tag)?;
                self.frameset_ok = false;
            }
            "option" => {
                if self.in_scope(Scope::Element, "select") {
                    self.generate_implied("optgroup");
                    if self.option_in_scope(false) { self.error("nested-option-start-tag")?; }
                } else if self.current_html() == "option" { self.pop(); }
                self.reconstruct_formatting()?;
                self.insert(tag)?;
            }
            "optgroup" => {
                if self.in_scope(Scope::Element, "select") {
                    self.generate_implied("");
                    if self.option_in_scope(true) { self.error("nested-option-group-start-tag")?; }
                } else if self.current_html() == "option" { self.pop(); }
                self.reconstruct_formatting()?;
                self.insert(tag)?;
            }
            "rb" | "rtc" => {
                if self.in_scope(Scope::Element, "ruby") {
                    self.generate_implied("");
                    if self.current_html() != "ruby" { self.error("unexpected-ruby-annotation")?; }
                }
                self.insert(tag)?;
            }
            "rp" | "rt" => {
                if self.in_scope(Scope::Element, "ruby") {
                    self.generate_implied("rtc");
                    if !matches!(self.current_html(), "rtc" | "ruby") { self.error("unexpected-ruby-annotation")?; }
                }
                self.insert(tag)?;
            }
            "math" => { self.reconstruct_formatting()?; self.insert_foreign(tag, Namespace::Other)?; }
            "svg" => { self.reconstruct_formatting()?; self.insert_foreign(tag, Namespace::Svg)?; }
            "caption" | "col" | "colgroup" | "frame" | "head" | "tbody" | "td" | "tfoot" | "th" | "thead" | "tr" => self.error("unexpected-start-tag")?,
            _ => { self.reconstruct_formatting()?; self.insert(tag)?; }
        }
        Ok(false)
    }

    pub(super) fn end_in_body(&mut self, name: &str) -> Result<bool, String> {
        match name {
            "template" => return self.end_template(),
            "body" | "html" => {
                if !self.in_scope(Scope::Element, "body") { self.error("unexpected-end-tag")?; return Ok(false); }
                if self.stack.iter().any(|&node| !may_stay_open(self.html(node))) { self.error("end-tag-with-open-elements")?; }
                self.mode = Mode::AfterBody;
                return Ok(name == "html");
            }
            "address" | "article" | "aside" | "blockquote" | "button" | "center" | "details" | "dialog" | "dir" | "div" | "dl"
            | "fieldset" | "figcaption" | "figure" | "footer" | "header" | "hgroup" | "listing" | "main" | "menu" | "nav" | "ol"
            | "pre" | "search" | "section" | "select" | "summary" | "ul" => {
                if !self.in_scope(Scope::Element, name) { self.error("unexpected-end-tag")?; return Ok(false); }
                self.close_named(name, "")?;
            }
            "form" if !self.in_template()? => {
                let node = self.form.take();
                let Some(node) = node.filter(|&node| self.in_scope_where(Scope::Element, |open, _| open == node)) else {
                    self.error("unexpected-end-tag")?;
                    return Ok(false);
                };
                self.generate_implied("");
                if self.current() != node { self.error("end-tag-with-open-elements")?; }
                self.remove_open(node);
            }
            "form" => {
                if !self.in_scope(Scope::Element, "form") { self.error("unexpected-end-tag")?; return Ok(false); }
                self.close_named("form", "")?;
            }
            "p" => {
                if !self.paragraph_open()? { self.error("unexpected-end-tag")?; self.insert_named("p")?; }
                self.close_named("p", "p")?;
            }
            "li" => {
                if !self.in_scope(Scope::ListItem, "li") { self.error("unexpected-end-tag")?; return Ok(false); }
                self.close_named("li", "li")?;
            }
            "dd" | "dt" => {
                if !self.in_scope(Scope::Element, name) { self.error("unexpected-end-tag")?; return Ok(false); }
                self.close_named(name, name)?;
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if !self.in_scope_where(Scope::Element, |_, name| heading(name)) { self.error("unexpected-end-tag")?; return Ok(false); }
                self.generate_implied("");
                if self.current_html() != name { self.error("end-tag-with-open-elements")?; }
                self.pop_until(heading);
            }
            "a" | "b" | "big" | "code" | "em" | "font" | "i" | "nobr" | "s" | "small" | "strike" | "strong" | "tt" | "u" => self.adopt(name)?,
            "applet" | "marquee" | "object" => {
                if !self.in_scope(Scope::Element, name) { self.error("unexpected-end-tag")?; return Ok(false); }
                self.close_named(name, "")?;
                self.formatting.clear_to_marker();
            }
            "br" => { self.error("unexpected-end-tag")?; self.insert_content_void(&mut Tag::bare("br"))?; }
            _ => self.end_other(name)?,
        }
        Ok(false)
    }

    /// Close an ordinary element unless a special element is in the way.
    pub(super) fn end_other(&mut self, name: &str) -> Result<(), String> {
        for at in (1..self.stack.len()).rev() {
            let node = self.stack[at];
            if self.html(node) == name {
                self.generate_implied(name);
                if self.current() != node { self.error("end-tag-with-open-elements")?; }
                self.stack.truncate(at);
                return Ok(());
            }
            if self.special(node) { break; }
        }
        self.error("unexpected-end-tag")
    }

    fn insert_formatting(&mut self, tag: &mut Tag) -> Result<(), String> {
        self.reconstruct_formatting()?;
        let node = self.insert(tag)?;
        self.push_formatting(node)
    }

    fn insert_content_void(&mut self, tag: &mut Tag) -> Result<(), String> {
        self.reconstruct_formatting()?;
        self.insert_void(tag)?;
        self.frameset_ok = false;
        Ok(())
    }

    fn option_in_scope(&self, group: bool) -> bool {
        self.in_scope_where(Scope::Element, |_, name| name == "option" || group && name == "optgroup")
    }

    fn paragraph_open(&mut self) -> Result<bool, String> { self.stack.paragraph_in_button_scope(&self.doc) }

    fn close_open_paragraph(&mut self) -> Result<(), String> {
        if !self.paragraph_open()? { return Ok(()); }
        self.close_named("p", "p")
    }

    /// Close a list item or definition that a new sibling ends.
    fn close_prior_item(&mut self, targets: &[&str]) -> Result<(), String> {
        self.frameset_ok = false;
        for at in (0..self.stack.len()).rev() {
            let node = self.stack[at];
            let name = self.html(node);
            if let Some(&target) = targets.iter().find(|&&target| target == name) {
                self.close_named(target, target)?;
                break;
            }
            if self.special(node) && !matches!(name, "address" | "div" | "p") { break; }
        }
        self.close_open_paragraph()
    }

    /// Add the attributes that a repeated html or body tag introduces.
    fn merge(&mut self, node: usize, tag: &mut Tag) -> Result<(), String> {
        self.doc.merge_attributes(node, tag, node == self.stack[0], self.options.check)
    }
}
