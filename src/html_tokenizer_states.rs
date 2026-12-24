//! Transitions of the HTML tokenizer. Each arm inspects the current character
//! and either consumes it or leaves it for the next state to reconsume.
use super::*;
use State::*;

impl Tokenizer {
    fn go<'a>(&mut self, state: State) -> Result<Option<Token<'a>>, String> {
        self.state = state;
        Ok(None)
    }

    /// Add held characters and continue in `state` with the current one.
    fn literal<'a>(&mut self, input: &str, text: &str, state: State) -> Result<Option<Token<'a>>, String> {
        self.run.text(input, self.position, text)?;
        self.go(state)
    }

    fn reference<'a>(&mut self, state: State) -> Result<Option<Token<'a>>, String> {
        self.after = state;
        self.position += 1;
        self.go(Reference)
    }

    fn in_attribute(&self) -> bool { matches!(self.after, AttributeQuoted(_) | AttributeUnquoted) }

    pub(super) fn step<'a>(&mut self, input: &'a str, current: Option<u8>, last: bool, foreign: bool, check: Cancel<'_>)
        -> Result<Option<Token<'a>>, String>
    {
        let bytes = input.as_bytes();
        let rest = &bytes[self.position..];
        match self.state {
            // Text
            Data | Rcdata => match current {
                None => self.end(input),
                Some(b'&') => self.reference(self.state),
                Some(b'<') => {
                    self.position += 1;
                    self.go(if self.state == Data { TagOpen } else { RcdataLess })
                }
                Some(0) if self.state == Data => {
                    self.error("unexpected-null-character")?;
                    self.position += 1;
                    self.run.source(input, self.position - 1, self.position)?;
                    Ok(None)
                }
                Some(0) => { self.replace_null(input)?; Ok(None) }
                Some(_) => { self.collect(input, check, |byte| matches!(byte, b'<' | b'&'))?; Ok(None) }
            },
            Rawtext | Script => match current {
                None => self.end(input),
                Some(b'<') => {
                    self.position += 1;
                    self.go(if self.state == Script { ScriptLess } else { RawtextLess })
                }
                Some(0) => { self.replace_null(input)?; Ok(None) }
                Some(_) => { self.collect(input, check, |byte| byte == b'<')?; Ok(None) }
            },
            Plaintext => match current {
                None => self.end(input),
                Some(0) => { self.replace_null(input)?; Ok(None) }
                Some(_) => { self.collect(input, check, |_| false)?; Ok(None) }
            },

            // Tags
            TagOpen => match current {
                Some(b'!') => { self.position += 1; self.go(MarkupDeclaration) }
                Some(b'/') => { self.position += 1; self.go(EndTagOpen) }
                Some(byte) if byte.is_ascii_alphabetic() => {
                    if let Some(text) = self.flush(input)? { return Ok(Some(text)); }
                    self.open_tag(false);
                    self.go(TagName)
                }
                Some(b'?') => {
                    if let Some(text) = self.flush(input)? { return Ok(Some(text)); }
                    self.in_token = true;
                    self.append(input)?;
                    self.go(InstructionOpen)
                }
                None => { self.error("eof-before-tag-name")?; self.literal(input, "<", Data) }
                Some(_) => { self.error("invalid-first-character-of-tag-name")?; self.literal(input, "<", Data) }
            },
            EndTagOpen => match current {
                Some(byte) if byte.is_ascii_alphabetic() => {
                    if let Some(text) = self.flush(input)? { return Ok(Some(text)); }
                    self.open_tag(true);
                    self.go(TagName)
                }
                Some(b'>') => { self.error("missing-end-tag-name")?; self.position += 1; self.go(Data) }
                None => { self.error("eof-before-tag-name")?; self.literal(input, "</", Data) }
                Some(_) => {
                    if let Some(text) = self.flush(input)? { return Ok(Some(text)); }
                    self.error("invalid-first-character-of-tag-name")?;
                    self.in_token = true;
                    self.go(BogusComment)
                }
            },
            TagName => match current {
                None => { self.name_tag(input)?; self.error("eof-in-tag")?; Ok(self.abandon()) }
                Some(byte) if space(byte) => { self.name_tag(input)?; self.bump(bytes); self.go(BeforeAttributeName) }
                Some(b'/') => { self.name_tag(input)?; self.position += 1; self.go(SelfClosing) }
                Some(b'>') => { self.name_tag(input)?; self.emit_tag(input) }
                Some(0) => { self.tag.clean = false; self.replace_null(input)?; Ok(None) }
                Some(_) => { self.collect(input, check, |byte| space(byte) || matches!(byte, b'/' | b'>'))?; Ok(None) }
            },
            BeforeAttributeName => match current {
                Some(byte) if space(byte) => { self.bump(bytes); Ok(None) }
                None | Some(b'/' | b'>') => self.go(AfterAttributeName),
                Some(byte) => {
                    self.commit_attribute(input)?;
                    if byte == b'=' {
                        self.tag_error("unexpected-equals-sign-before-attribute-name")?;
                        self.append(input)?;
                    }
                    self.go(AttributeName)
                }
            },
            AttributeName => match current {
                None | Some(b'/' | b'>') => { self.name_attribute(input)?; self.go(AfterAttributeName) }
                Some(byte) if space(byte) => { self.name_attribute(input)?; self.go(AfterAttributeName) }
                Some(b'=') => { self.name_attribute(input)?; self.position += 1; self.go(BeforeAttributeValue) }
                Some(0) => { self.tag.clean = false; self.replace_null(input)?; Ok(None) }
                Some(b'"' | b'\'' | b'<') => {
                    self.tag_error("unexpected-character-in-attribute-name")?;
                    self.append(input)?;
                    Ok(None)
                }
                Some(_) => {
                    self.collect(input, check, |byte| space(byte) || matches!(byte, b'/' | b'>' | b'=' | b'"' | b'\'' | b'<'))?;
                    Ok(None)
                }
            },
            AfterAttributeName => match current {
                None => { self.error("eof-in-tag")?; Ok(self.abandon()) }
                Some(byte) if space(byte) => { self.bump(bytes); Ok(None) }
                Some(b'/') => { self.position += 1; self.go(SelfClosing) }
                Some(b'=') => { self.position += 1; self.go(BeforeAttributeValue) }
                Some(b'>') => self.emit_tag(input),
                Some(_) => { self.commit_attribute(input)?; self.go(AttributeName) }
            },
            BeforeAttributeValue => match current {
                Some(byte) if space(byte) => { self.bump(bytes); Ok(None) }
                Some(quote @ (b'"' | b'\'')) => { self.position += 1; self.go(AttributeQuoted(quote)) }
                Some(b'>') => { self.tag_error("missing-attribute-value")?; self.emit_tag(input) }
                _ => self.go(AttributeUnquoted),
            },
            AttributeQuoted(quote) => match current {
                None => { self.error("eof-in-tag")?; Ok(self.abandon()) }
                Some(byte) if byte == quote => { self.position += 1; self.go(AfterAttributeQuoted) }
                Some(b'&') => self.reference(self.state),
                Some(0) => { self.tag.clean = false; self.replace_null(input)?; Ok(None) }
                Some(_) => { self.collect(input, check, |byte| byte == quote || byte == b'&')?; Ok(None) }
            },
            AttributeUnquoted => match current {
                None => { self.error("eof-in-tag")?; Ok(self.abandon()) }
                Some(byte) if space(byte) => { self.bump(bytes); self.go(BeforeAttributeName) }
                Some(b'&') => self.reference(self.state),
                Some(b'>') => self.emit_tag(input),
                Some(0) => { self.tag.clean = false; self.replace_null(input)?; Ok(None) }
                Some(b'"' | b'\'' | b'<' | b'=' | b'`') => {
                    self.tag_error("unexpected-character-in-unquoted-attribute-value")?;
                    self.append(input)?;
                    Ok(None)
                }
                Some(_) => {
                    self.collect(input, check, |byte| space(byte)
                        || matches!(byte, b'&' | b'>' | b'"' | b'\'' | b'<' | b'=' | b'`'))?;
                    Ok(None)
                }
            },
            AfterAttributeQuoted => match current {
                None => { self.error("eof-in-tag")?; Ok(self.abandon()) }
                Some(byte) if space(byte) => { self.bump(bytes); self.go(BeforeAttributeName) }
                Some(b'/') => { self.position += 1; self.go(SelfClosing) }
                Some(b'>') => self.emit_tag(input),
                Some(_) => { self.tag_error("missing-whitespace-between-attributes")?; self.go(BeforeAttributeName) }
            },
            SelfClosing => match current {
                None => { self.error("eof-in-tag")?; Ok(self.abandon()) }
                Some(b'>') => { self.tag.self_closing = true; self.emit_tag(input) }
                Some(_) => { self.tag_error("unexpected-solidus-in-tag")?; self.go(BeforeAttributeName) }
            },

            // End tags inside RCDATA, RAWTEXT and script data
            RcdataLess | RawtextLess | ScriptLess | ScriptEscapedLess => {
                let text = match self.state {
                    RcdataLess => Rcdata, RawtextLess => Rawtext, ScriptLess => Script, _ => ScriptEscaped,
                };
                match current {
                    Some(b'/') => {
                        self.position += 1;
                        self.text = text;
                        self.held.clear();
                        self.held.push_str("</");
                        self.go(TextEndOpen)
                    }
                    Some(b'!') if text == Script => { self.position += 1; self.literal(input, "<!", ScriptEscapeStart) }
                    Some(byte) if text == ScriptEscaped && byte.is_ascii_alphabetic() => {
                        self.held.clear();
                        self.literal(input, "<", ScriptDoubleStart)
                    }
                    _ => self.literal(input, "<", text),
                }
            }
            TextEndOpen => match current {
                Some(byte) if byte.is_ascii_alphabetic() => self.go(TextEndName),
                _ => self.literal(input, "</", self.text),
            },
            TextEndName => {
                let name = &self.held[2..];
                match current {
                    // A name longer than the open element can only be text.
                    Some(byte) if byte.is_ascii_alphabetic() && name.len() < self.last_start.len() => {
                        self.position += 1;
                        reserve(&mut self.held, 1)?;
                        self.held.push(char::from(byte));
                        Ok(None)
                    }
                    Some(byte) if (space(byte) || matches!(byte, b'/' | b'>'))
                        && !name.is_empty() && name.eq_ignore_ascii_case(&self.last_start) =>
                    {
                        if let Some(text) = self.flush(input)? { return Ok(Some(text)); }
                        self.open_tag(true);
                        self.tag.name = copy(&self.last_start)?;
                        match byte {
                            b'>' => self.emit_tag(input),
                            b'/' => { self.position += 1; self.go(SelfClosing) }
                            _ => { self.bump(bytes); self.go(BeforeAttributeName) }
                        }
                    }
                    _ => {
                        self.run.text(input, self.position, &self.held)?;
                        self.go(self.text)
                    }
                }
            }

            // Script data that looks like an HTML comment
            ScriptEscapeStart | ScriptEscapeStartDash => match current {
                Some(b'-') => {
                    self.append(input)?;
                    self.go(if self.state == ScriptEscapeStart { ScriptEscapeStartDash } else { ScriptEscapedDashDash })
                }
                _ => self.go(Script),
            },
            ScriptEscaped | ScriptEscapedDash | ScriptEscapedDashDash => match current {
                None => self.end_escaped(input),
                Some(b'-') => {
                    self.append(input)?;
                    self.go(if self.state == ScriptEscaped { ScriptEscapedDash } else { ScriptEscapedDashDash })
                }
                Some(b'<') => { self.position += 1; self.go(ScriptEscapedLess) }
                Some(b'>') if self.state == ScriptEscapedDashDash => { self.append(input)?; self.go(Script) }
                Some(0) => { self.replace_null(input)?; self.go(ScriptEscaped) }
                Some(_) => { self.collect(input, check, |byte| matches!(byte, b'-' | b'<'))?; self.go(ScriptEscaped) }
            },
            ScriptDoubleStart | ScriptDoubleEnd => {
                let (matched, other) = if self.state == ScriptDoubleStart { (ScriptDouble, ScriptEscaped) }
                    else { (ScriptEscaped, ScriptDouble) };
                match current {
                    Some(byte) if space(byte) || matches!(byte, b'/' | b'>') => {
                        self.append(input)?;
                        self.go(if self.held == "script" { matched } else { other })
                    }
                    Some(byte) if byte.is_ascii_alphabetic() => {
                        // Seven letters are enough to know that the name differs.
                        if self.held.len() <= "script".len() { self.held.push(char::from(byte.to_ascii_lowercase())); }
                        self.append(input)?;
                        Ok(None)
                    }
                    _ => self.go(other),
                }
            }
            ScriptDouble | ScriptDoubleDash | ScriptDoubleDashDash => match current {
                None => self.end_escaped(input),
                Some(b'-') => {
                    self.append(input)?;
                    self.go(if self.state == ScriptDouble { ScriptDoubleDash } else { ScriptDoubleDashDash })
                }
                Some(b'<') => { self.append(input)?; self.go(ScriptDoubleLess) }
                Some(b'>') if self.state == ScriptDoubleDashDash => { self.append(input)?; self.go(Script) }
                Some(0) => { self.replace_null(input)?; self.go(ScriptDouble) }
                Some(_) => { self.collect(input, check, |byte| matches!(byte, b'-' | b'<'))?; self.go(ScriptDouble) }
            },
            ScriptDoubleLess => match current {
                Some(b'/') => { self.held.clear(); self.append(input)?; self.go(ScriptDoubleEnd) }
                _ => self.go(ScriptDouble),
            },

            // Comments
            BogusComment => match current {
                None => self.emit_comment(input),
                Some(b'>') => { self.position += 1; self.emit_comment(input) }
                Some(0) => { self.replace_null(input)?; Ok(None) }
                Some(_) => { self.collect(input, check, |byte| byte == b'>')?; Ok(None) }
            },
            MarkupDeclaration => {
                if foreign && rest.starts_with(b"[CDATA[") {
                    self.position += 7;
                    self.entered_cdata = true;
                    return self.go(Cdata);
                }
                if incomplete(rest, last, &[b"--", b"doctype", b"[CDATA["]) { return self.suspend(input).map(Some); }
                if let Some(text) = self.flush(input)? { return Ok(Some(text)); }
                self.in_token = true;
                if rest.starts_with(b"--") {
                    self.position += 2;
                    self.go(CommentStart)
                } else if starts(rest, b"doctype") {
                    self.position += 7;
                    self.doctype = doctype::Token::default();
                    self.go(Doctype)
                } else if rest.starts_with(b"[CDATA[") {
                    // The last consumed character locates this error.
                    self.position += 6;
                    self.error("cdata-in-html-content")?;
                    self.position += 1;
                    self.literal(input, "[CDATA[", BogusComment)
                } else {
                    self.error("incorrectly-opened-comment")?;
                    self.go(BogusComment)
                }
            }
            CommentStart => match current {
                Some(b'-') => { self.position += 1; self.go(CommentStartDash) }
                Some(b'>') => {
                    self.error("abrupt-closing-of-empty-comment")?;
                    self.position += 1;
                    self.emit_comment(input)
                }
                _ => self.go(Comment),
            },
            CommentStartDash => match current {
                Some(b'-') => { self.position += 1; self.go(CommentEnd) }
                Some(b'>') => {
                    self.error("abrupt-closing-of-empty-comment")?;
                    self.position += 1;
                    self.emit_comment(input)
                }
                None => { self.error("eof-in-comment")?; self.emit_comment(input) }
                Some(_) => self.literal(input, "-", Comment),
            },
            Comment => match current {
                None => { self.error("eof-in-comment")?; self.emit_comment(input) }
                Some(b'<') => { self.append(input)?; self.go(CommentLess) }
                Some(b'-') => { self.position += 1; self.go(CommentEndDash) }
                Some(0) => { self.replace_null(input)?; Ok(None) }
                Some(_) => { self.collect(input, check, |byte| matches!(byte, b'<' | b'-'))?; Ok(None) }
            },
            CommentLess => match current {
                Some(b'!') => { self.append(input)?; self.go(CommentLessBang) }
                Some(b'<') => { self.append(input)?; Ok(None) }
                _ => self.go(Comment),
            },
            CommentLessBang => match current {
                Some(b'-') => { self.position += 1; self.go(CommentLessBangDash) }
                _ => self.go(Comment),
            },
            CommentLessBangDash => match current {
                Some(b'-') => { self.position += 1; self.go(CommentLessBangDashDash) }
                _ => self.go(CommentEndDash),
            },
            CommentLessBangDashDash => {
                if !matches!(current, None | Some(b'>')) { self.error("nested-comment")?; }
                self.go(CommentEnd)
            }
            CommentEndDash => match current {
                Some(b'-') => { self.position += 1; self.go(CommentEnd) }
                None => { self.error("eof-in-comment")?; self.emit_comment(input) }
                Some(_) => self.literal(input, "-", Comment),
            },
            CommentEnd => match current {
                Some(b'>') => { self.position += 1; self.emit_comment(input) }
                Some(b'!') => { self.position += 1; self.go(CommentEndBang) }
                Some(b'-') => { self.position += 1; self.literal(input, "-", CommentEnd) }
                None => { self.error("eof-in-comment")?; self.emit_comment(input) }
                Some(_) => self.literal(input, "--", Comment),
            },
            CommentEndBang => match current {
                Some(b'-') => {
                    self.run.text(input, self.position, "--!")?;
                    self.position += 1;
                    self.go(CommentEndDash)
                }
                Some(b'>') => {
                    self.error("incorrectly-closed-comment")?;
                    self.position += 1;
                    self.emit_comment(input)
                }
                None => { self.error("eof-in-comment")?; self.emit_comment(input) }
                Some(_) => self.literal(input, "--!", Comment),
            },

            Doctype | BeforeDoctypeName | DoctypeName | AfterDoctypeName | AfterPublicKeyword | BeforePublicId
            | PublicId(_) | AfterPublicId | BetweenIds | AfterSystemKeyword | BeforeSystemId | SystemId(_)
            | AfterSystemId | BogusDoctype => self.doctype(input, current, last, check),

            // CDATA sections, whose NULLs belong to the tree builder
            Cdata => match current {
                None => match self.flush(input)? {
                    Some(text) => Ok(Some(text)),
                    None => { self.error("eof-in-cdata")?; Ok(Some(Token::End)) }
                },
                Some(b']') => { self.position += 1; self.go(CdataBracket) }
                Some(0) => self.append(input).map(|()| None),
                Some(_) => { self.collect(input, check, |byte| byte == b']')?; Ok(None) }
            },
            CdataBracket => match current {
                Some(b']') => { self.position += 1; self.go(CdataEnd) }
                _ => self.literal(input, "]", Cdata),
            },
            CdataEnd => match current {
                Some(b']') => { self.position += 1; self.literal(input, "]", CdataEnd) }
                Some(b'>') => { self.position += 1; self.go(Data) }
                _ => self.literal(input, "]]", Cdata),
            },

            // Processing instructions. The run starts with '?', which only a
            // bogus comment keeps.
            InstructionOpen => match current {
                Some(byte) if byte.is_ascii_alphabetic() || byte == b'_' => self.go(InstructionTarget),
                None => { self.error("eof-in-processing-instruction")?; Ok(self.abandon()) }
                Some(_) => {
                    self.error("invalid-first-character-of-processing-instruction-target")?;
                    self.go(BogusComment)
                }
            },
            InstructionTarget => match current {
                None => { self.error("eof-in-processing-instruction")?; Ok(self.abandon()) }
                Some(byte) if space(byte) || matches!(byte, b'?' | b'>') => {
                    let target = &self.run.view(input)[1..];
                    if target.eq_ignore_ascii_case("xml") || target.eq_ignore_ascii_case("xml-stylesheet") {
                        self.error("disallowed-processing-instruction-target")?;
                        return self.go(BogusComment);
                    }
                    self.target = copy(target)?;
                    self.run.clear();
                    self.go(AfterInstructionTarget)
                }
                Some(byte) if instruction_name(byte) => { self.collect(input, check, |byte| !instruction_name(byte))?; Ok(None) }
                Some(_) => { self.error("invalid-processing-instruction-target")?; self.go(BogusComment) }
            },
            AfterInstructionTarget => match current {
                Some(byte) if space(byte) => { self.bump(bytes); Ok(None) }
                _ => self.go(InstructionData),
            },
            InstructionData => match current {
                None => { self.error("eof-in-processing-instruction")?; Ok(self.abandon()) }
                Some(b'?') => { self.position += 1; self.go(InstructionQuestion) }
                Some(b'>') => self.emit_instruction(input),
                Some(0) => self.append(input).map(|()| None),
                Some(_) => { self.collect(input, check, |byte| matches!(byte, b'?' | b'>'))?; Ok(None) }
            },
            InstructionQuestion => match current {
                None => { self.error("eof-in-processing-instruction")?; Ok(self.abandon()) }
                Some(b'>') => self.emit_instruction(input),
                Some(_) => self.literal(input, "?", InstructionData),
            },

            // Character references. The ampersand is held until its meaning is known.
            Reference => match current {
                Some(byte) if byte.is_ascii_alphanumeric() => self.go(NamedReference),
                Some(b'#') => {
                    self.position += 1;
                    self.number = 0;
                    self.held.clear();
                    self.held.push_str("&#");
                    self.go(NumericReference)
                }
                _ => self.literal(input, "&", self.after),
            },
            NamedReference => {
                let candidate = &rest[..rest.len().min(named_references::MAX_NAME_BYTES)];
                // Later input may complete a longer name, or change what follows a short one.
                if !last && rest.len() <= named_references::MAX_NAME_BYTES && candidate.iter().all(u8::is_ascii_alphanumeric) {
                    return self.suspend(input).map(Some);
                }
                let Some((value, length, semicolon)) = named_references::longest(candidate) else {
                    return self.literal(input, "&", AmbiguousAmpersand);
                };
                if !semicolon && self.in_attribute()
                    && rest.get(length).is_some_and(|&byte| byte == b'=' || byte.is_ascii_alphanumeric())
                {
                    self.run.text(input, self.position, "&")?;
                    self.run.source(input, self.position, self.position + length)?;
                    self.position += length;
                    return self.go(self.after);
                }
                self.position += length;
                if !semicolon { self.error("missing-semicolon-after-character-reference")?; }
                self.run.text(input, self.position, value)?;
                self.go(self.after)
            }
            AmbiguousAmpersand => match current {
                Some(byte) if byte.is_ascii_alphanumeric() => {
                    self.collect(input, check, |byte| !byte.is_ascii_alphanumeric())?;
                    Ok(None)
                }
                Some(b';') => { self.error("unknown-named-character-reference")?; self.go(self.after) }
                _ => self.go(self.after),
            },
            NumericReference => match current {
                Some(byte @ (b'x' | b'X')) => {
                    self.position += 1;
                    self.held.push(char::from(byte));
                    self.go(HexStart)
                }
                Some(byte) if byte.is_ascii_digit() => self.go(Decimal),
                _ => self.missing_digits(input),
            },
            HexStart => match current {
                Some(byte) if byte.is_ascii_hexdigit() => self.go(Hex),
                _ => self.missing_digits(input),
            },
            Hex | Decimal => {
                let radix = if self.state == Hex { 16 } else { 10 };
                match current {
                    Some(byte) if char::from(byte).is_digit(radix) => {
                        let digit = char::from(byte).to_digit(radix).unwrap_or(0);
                        self.number = self.number.saturating_mul(radix).saturating_add(digit);
                        self.position += 1;
                        return Ok(None);
                    }
                    Some(b';') => self.position += 1,
                    _ => self.error("missing-semicolon-after-character-reference")?,
                }
                if let Some(code) = named_references::numeric_error(self.number) { self.error(code)?; }
                let mut encoded = [0; 4];
                let value = named_references::numeric_character(self.number).encode_utf8(&mut encoded);
                self.run.text(input, self.position, value)?;
                self.go(self.after)
            }
        }
    }

    fn missing_digits<'a>(&mut self, input: &str) -> Result<Option<Token<'a>>, String> {
        self.error("absence-of-digits-in-numeric-character-reference")?;
        self.run.text(input, self.position, &self.held)?;
        self.go(self.after)
    }

    fn end_escaped<'a>(&mut self, input: &'a str) -> Result<Option<Token<'a>>, String> {
        if let Some(text) = self.flush(input)? { return Ok(Some(text)); }
        self.error("eof-in-script-html-comment-like-text")?;
        Ok(Some(Token::End))
    }

    fn emit_instruction<'a>(&mut self, input: &str) -> Result<Option<Token<'a>>, String> {
        self.position += 1;
        self.state = Data;
        self.in_token = false;
        Ok(Some(Token::Instruction { target: std::mem::take(&mut self.target), data: self.run.string(input)? }))
    }

    /// Emit a DOCTYPE that ends before its syntax is complete.
    fn broken_doctype<'a>(&mut self, input: &str, code: &'static str) -> Result<Option<Token<'a>>, String> {
        self.error(code)?;
        self.doctype.force_quirks = true;
        self.finish_doctype(input)
    }

    fn finish_doctype<'a>(&mut self, input: &str) -> Result<Option<Token<'a>>, String> {
        match self.state {
            PublicId(_) => self.doctype.public = Some(self.run.string(input)?),
            SystemId(_) => self.doctype.system = Some(self.run.string(input)?),
            _ => {}
        }
        if self.position < input.len() { self.position += 1; }
        self.emit_doctype()
    }

    fn doctype<'a>(&mut self, input: &'a str, current: Option<u8>, last: bool, check: Cancel<'_>)
        -> Result<Option<Token<'a>>, String>
    {
        let bytes = input.as_bytes();
        let spacing = current.is_some_and(space);
        match self.state {
            BogusDoctype => return match current {
                None | Some(b'>') => self.finish_doctype(input),
                Some(0) => { self.error("unexpected-null-character")?; self.position += 1; Ok(None) }
                Some(_) => {
                    self.collect(input, check, |byte| byte == b'>')?;
                    self.run.clear();
                    Ok(None)
                }
            },
            DoctypeName => return match current {
                None => {
                    self.name_doctype(input)?;
                    self.broken_doctype(input, "eof-in-doctype")
                }
                Some(b'>') => { self.name_doctype(input)?; self.finish_doctype(input) }
                Some(_) if spacing => { self.name_doctype(input)?; self.bump(bytes); self.go(AfterDoctypeName) }
                Some(0) => { self.replace_null(input)?; Ok(None) }
                Some(_) => { self.collect(input, check, |byte| space(byte) || byte == b'>')?; Ok(None) }
            },
            PublicId(quote) | SystemId(quote) => {
                let public = matches!(self.state, PublicId(_));
                return match current {
                    None => self.broken_doctype(input, "eof-in-doctype"),
                    Some(byte) if byte == quote => {
                        let value = self.run.string(input)?;
                        self.position += 1;
                        if public {
                            self.doctype.public = Some(value);
                            self.go(AfterPublicId)
                        } else {
                            self.doctype.system = Some(value);
                            self.go(AfterSystemId)
                        }
                    }
                    Some(b'>') => self.broken_doctype(input,
                        if public { "abrupt-doctype-public-identifier" } else { "abrupt-doctype-system-identifier" }),
                    Some(0) => { self.replace_null(input)?; Ok(None) }
                    Some(_) => { self.collect(input, check, |byte| byte == quote || byte == b'>')?; Ok(None) }
                };
            }
            _ => {}
        }
        // The remaining states share their end of input and spacing rules.
        let Some(byte) = current else { return self.broken_doctype(input, "eof-in-doctype") };
        if spacing {
            self.bump(bytes);
            return self.go(match self.state {
                Doctype => BeforeDoctypeName,
                AfterPublicKeyword => BeforePublicId,
                AfterPublicId => BetweenIds,
                AfterSystemKeyword => BeforeSystemId,
                state => state,
            });
        }
        let quote = matches!(byte, b'"' | b'\'');
        match (self.state, byte) {
            (Doctype, b'>') => self.go(BeforeDoctypeName),
            (Doctype, _) => { self.error("missing-whitespace-before-doctype-name")?; self.go(BeforeDoctypeName) }
            (BeforeDoctypeName, b'>') => self.broken_doctype(input, "missing-doctype-name"),
            (BeforeDoctypeName, _) => self.go(DoctypeName),
            (AfterDoctypeName | AfterPublicId | BetweenIds | AfterSystemId, b'>') => self.finish_doctype(input),
            (AfterDoctypeName, _) => {
                let rest = &bytes[self.position..];
                if incomplete(rest, last, &[b"public", b"system"]) { return self.suspend(input).map(Some); }
                if starts(rest, b"public") { self.position += 6; return self.go(AfterPublicKeyword); }
                if starts(rest, b"system") { self.position += 6; return self.go(AfterSystemKeyword); }
                self.error("invalid-character-sequence-after-doctype-name")?;
                self.doctype.force_quirks = true;
                self.go(BogusDoctype)
            }
            (AfterPublicKeyword | BeforePublicId, _) if quote => {
                if self.state == AfterPublicKeyword { self.error("missing-whitespace-after-doctype-public-keyword")?; }
                self.position += 1;
                self.go(PublicId(byte))
            }
            (AfterPublicKeyword | BeforePublicId, b'>') => self.broken_doctype(input, "missing-doctype-public-identifier"),
            (AfterPublicKeyword | BeforePublicId, _) => {
                self.error("missing-quote-before-doctype-public-identifier")?;
                self.doctype.force_quirks = true;
                self.go(BogusDoctype)
            }
            (AfterPublicId | BetweenIds | AfterSystemKeyword | BeforeSystemId, _) if quote => {
                if self.state == AfterPublicId { self.error("missing-whitespace-between-doctype-public-and-system-identifiers")?; }
                if self.state == AfterSystemKeyword { self.error("missing-whitespace-after-doctype-system-keyword")?; }
                self.position += 1;
                self.go(SystemId(byte))
            }
            (AfterSystemKeyword | BeforeSystemId, b'>') => self.broken_doctype(input, "missing-doctype-system-identifier"),
            (AfterSystemId, _) => {
                // This one leaves the document mode unchanged.
                self.error("unexpected-character-after-doctype-system-identifier")?;
                self.go(BogusDoctype)
            }
            _ => {
                self.error("missing-quote-before-doctype-system-identifier")?;
                self.doctype.force_quirks = true;
                self.go(BogusDoctype)
            }
        }
    }

    fn name_doctype(&mut self, input: &str) -> Result<(), String> {
        let mut name = self.run.string(input)?;
        name.make_ascii_lowercase();
        self.doctype.name = Some(name);
        Ok(())
    }
}

fn instruction_name(byte: u8) -> bool { byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') }
