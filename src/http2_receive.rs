use super::*;

fn debit(left: &mut usize, count: usize) -> Result<()> {
    *left = left.checked_sub(count).ok_or(Error::Connection(Code::Calm))?;
    Ok(())
}

fn complete(id: u32, s: &mut Stream) -> Result<()> {
    if s.response_length.is_some_and(|n| n != s.received) {
        return Err(Error::Stream(id, Code::Protocol));
    }
    s.remote_end = true;
    Ok(())
}

impl Client<'_> {
    /// Consume at most one frame, leaving the remaining input with the caller.
    /// Frame and control allowances are cumulative over this connection.
    pub fn receive(&mut self, input: &mut &[u8], mut stop: impl FnMut() -> bool) -> Result<Event> {
        self.active()?;
        let result = self.read(input, &mut stop);
        match result {
            Err(Error::Connection(code)) => Err(self.fail(code)),
            Err(Error::Stream(id, code)) => {
                // Escalate if sending a reset would target an idle or closed stream.
                if !self.streams.contains_key(&id) {
                    return Err(self.fail(code));
                }
                if self.note_reset(id).is_err() { return Err(self.fail(Code::Calm)); }
                if self.queue(RESET, 0, id, &(code as u32).to_be_bytes()).is_err() {
                    return Err(self.fail(Code::Calm));
                }
                self.streams.remove(&id);
                Err(Error::Stream(id, code))
            }
            Err(Error::Cancelled) => {
                self.fail(Code::Cancel);
                Err(Error::Cancelled)
            }
            Err(Error::Output) => Err(self.fail(Code::Calm)),
            other => other,
        }
    }

    pub fn finish(&mut self) -> Result<()> {
        self.active()?;
        let incomplete = !self.preface || self.reader.pending() || self.pending.is_some()
            || !self.streams.is_empty();
        self.retired = true;
        self.streams.clear();
        self.pending = None;
        if incomplete { Err(Error::Truncated) } else { Ok(()) }
    }

    fn read(&mut self, input: &mut &[u8], stop: &mut impl FnMut() -> bool) -> Result<Event> {
        if stop() { return Err(Error::Cancelled); }
        let before = input.len();
        if self.limits.frames == 0 && !input.is_empty() { return Err(Error::Connection(Code::Calm)); }
        let frame = self.reader.read(input, self.limits.frame, self.limits.wire_bytes, stop)?;
        debit(&mut self.limits.wire_bytes, before - input.len())?;
        let Some(f) = frame else { return Ok(Event::NeedInput) };
        debit(&mut self.limits.frames, 1)?;
        if !self.preface && (f.kind != SETTINGS || f.flags & ACK != 0) {
            return Err(Error::Connection(Code::Protocol));
        }
        if self.pending.as_ref().is_some_and(|b| f.kind != CONTINUATION || b.id != f.id)
            || (self.pending.is_none() && f.kind == CONTINUATION)
        {
            return Err(Error::Connection(Code::Protocol));
        }
        if f.kind != DATA || f.payload.is_empty() {
            debit(&mut self.limits.controls, 1)?;
        }
        f.validate()?;
        let id = f.id;
        match f.kind {
            SETTINGS => self.settings(&f, stop),
            PING => {
                let ack = f.flags & ACK != 0;
                if !ack { self.queue(PING, ACK, 0, &f.payload)?; }
                let mut bytes = [0; 8];
                bytes.copy_from_slice(&f.payload);
                Ok(Event::Ping(bytes, ack))
            }
            GOAWAY => {
                let last = word(&f.payload)? & MAX;
                if last != 0 && last & 1 == 0 || self.remote_goaway.is_some_and(|n| last > n) {
                    return Err(Error::Connection(Code::Protocol));
                }
                let code = word(&f.payload[4..])?;
                if f.payload.len() - 8 > self.limits.debug { return Err(Error::Connection(Code::Calm)); }
                self.remote_goaway = Some(last);
                self.streams.retain(|&id, _| id <= last);
                Ok(Event::GoAway { last, code, debug: f.payload[8..].to_vec() })
            }
            PRIORITY => {
                let raw = word(&f.payload)?;
                Ok(Event::Priority { id, exclusive: raw > MAX, dependency: raw & MAX,
                    weight: u16::from(f.payload[4]) + 1 })
            }
            RESET => {
                if self.idle(id) { return Err(Error::Connection(Code::Protocol)); }
                if self.streams.remove(&id).is_some() {
                    Ok(Event::Reset(id, word(&f.payload)?))
                } else {
                    Ok(Event::Ignored)
                }
            }
            WINDOW => self.update(id, word(&f.payload)? & MAX),
            DATA => self.incoming_data(&f),
            HEADERS | CONTINUATION | PROMISE => self.headers(&f, stop),
            _ => Ok(Event::Ignored),
        }
    }

    fn settings(&mut self, f: &Frame, stop: &mut impl FnMut() -> bool) -> Result<Event> {
        if f.flags & ACK != 0 {
            if self.acknowledged { return Err(Error::Connection(Code::Protocol)); }
            self.decoder.acknowledged(0).map_err(|_| Error::Connection(Code::Compression))?;
            self.awaiting_push.clear();
            self.acknowledged = true;
            return Ok(Event::Acknowledged);
        }
        if f.payload.len() / 6 > self.limits.settings {
            return Err(Error::Connection(Code::Calm));
        }
        for pair in f.payload.chunks_exact(6) {
            if stop() { return Err(Error::Cancelled); }
            let key = u16::from_be_bytes([pair[0], pair[1]]);
            let value = word(&pair[2..])?;
            match key {
                1 => self.requests.peer_setting(value),
                2 if value != 0 => return Err(Error::Connection(Code::Protocol)),
                3 => self.peer_streams = value as usize,
                4 => {
                    if value > MAX { return Err(Error::Connection(Code::Flow)); }
                    let delta = i64::from(value) - self.initial;
                    for stream in self.streams.values_mut() {
                        if stop() { return Err(Error::Cancelled); }
                        stream.send += delta;
                        if stream.send > i64::from(MAX) { return Err(Error::Connection(Code::Flow)); }
                        stream.suspended |= stream.send < 0;
                    }
                    self.initial = i64::from(value);
                }
                5 if !(16384..=0xff_ffff).contains(&value) => return Err(Error::Connection(Code::Protocol)),
                5 => self.peer_frame = value as usize,
                6 => self.peer_section = value as usize,
                _ => {}
            }
        }
        self.preface = true;
        self.queue(SETTINGS, ACK, 0, &[])?;
        Ok(Event::Settings)
    }

    fn update(&mut self, id: u32, amount: u32) -> Result<Event> {
        if id == 0 {
            if amount == 0 { return Err(Error::Connection(Code::Protocol)); }
            self.send += i64::from(amount);
            if self.send > i64::from(MAX) { return Err(Error::Connection(Code::Flow)); }
        } else {
            if self.idle(id) { return Err(Error::Connection(Code::Protocol)); }
            let Some(s) = self.streams.get_mut(&id) else {
                if amount == 0 { return Err(Error::Connection(Code::Protocol)); }
                return Ok(Event::Ignored);
            };
            if amount == 0 { return Err(Error::Stream(id, Code::Protocol)); }
            if s.local_end { return Ok(Event::Ignored); }
            s.send += i64::from(amount);
            if s.send > i64::from(MAX) { return Err(Error::Stream(id, Code::Flow)); }
            if s.send > 0 { s.suspended = false; }
        }
        Ok(Event::Window(id, amount))
    }

    fn incoming_data(&mut self, f: &Frame) -> Result<Event> {
        let id = f.id;
        let (_, data) = fragment(DATA, f.flags, &f.payload)?;
        if self.idle(id) { return Err(Error::Connection(Code::Protocol)); }
        let charged = f.payload.len() as u32;
        self.receive -= i64::from(charged);
        if self.receive < 0 { return Err(Error::Connection(Code::Flow)); }
        let Some(s) = self.streams.get_mut(&id) else { return Ok(Event::DiscardedData(charged)) };
        if s.remote_end { return Err(Error::Stream(id, Code::StreamClosed)); }
        s.receive -= i64::from(charged);
        if s.receive < 0 { return Err(Error::Stream(id, Code::Flow)); }
        if !s.response || (s.no_body && !data.is_empty()) {
            return Err(Error::Stream(id, Code::Protocol));
        }
        s.received = s.received.checked_add(data.len() as u64).ok_or(Error::Stream(id, Code::Calm))?;
        if s.received > self.limits.body { return Err(Error::Stream(id, Code::Calm)); }
        if s.response_length.is_some_and(|n| n < s.received) {
            return Err(Error::Stream(id, Code::Protocol));
        }
        let end = f.flags & END_STREAM != 0;
        if end { complete(id, s)?; }
        self.retire_if_done(id);
        Ok(Event::Data { id, bytes: data.to_vec(), charged, end })
    }

    fn headers(&mut self, f: &Frame, stop: &mut impl FnMut() -> bool) -> Result<Event> {
        let id = f.id;
        let (mut block, bytes) = if f.kind == CONTINUATION {
            (self.pending.take().ok_or(Error::Connection(Code::Protocol))?, f.payload.as_slice())
        } else {
            if self.idle(id) { return Err(Error::Connection(Code::Protocol)); }
            let (promised, data) = fragment(f.kind, f.flags, &f.payload)?;
            if let Some(p) = promised {
                if self.acknowledged || id & 1 == 0 || p & 1 != 0 || p <= self.promised
                    || (!self.awaiting_push.contains(&id) && !self.streams.get(&id).is_some_and(|s| !s.remote_end))
                {
                    return Err(Error::Connection(Code::Protocol));
                }
                self.promised = p;
            }
            (Block { id, promised, end: f.flags & END_STREAM != 0, count: 0, bytes: Vec::new() }, data)
        };
        let limits = self.limits.compression;
        block.count += 1;
        if block.count > limits.frames.min(256)
            || bytes.len() > limits.block.min(262144).saturating_sub(block.bytes.len())
        {
            return Err(Error::Connection(Code::Calm));
        }
        block.bytes.try_reserve_exact(bytes.len()).map_err(|_| Error::Connection(Code::Calm))?;
        block.bytes.extend_from_slice(bytes);
        if f.flags & END_HEADERS == 0 {
            self.pending = Some(block);
            return Ok(Event::Ignored);
        }
        if stop() { return Err(Error::Cancelled); }
        let decoded = match self.decoder.decode(&block.bytes, block.count) {
            Ok(fields) => Some(fields),
            Err(e) if e.section_only() => None,
            Err(hpack::Error::BlockLimit | hpack::Error::FrameLimit | hpack::Error::Allocation
                | hpack::Error::ConnectionLimit | hpack::Error::AggregateLimit) => {
                return Err(Error::Connection(Code::Calm));
            }
            Err(_) => return Err(Error::Connection(Code::Compression)),
        };
        if stop() { return Err(Error::Cancelled); }
        if let Some(p) = block.promised {
            let code = match decoded {
                None => Code::Calm,
                Some(fields) => {
                    let valid = fields::validate(fields, Section::Request).is_some_and(|info| {
                        matches!(info.method, Some(b"GET" | b"HEAD"))
                            && info.length.unwrap_or(0) == 0
                            && self.streams.get(&id).is_some_and(|s| {
                                info.authority == Some(s.authority.as_slice())
                                    && info.scheme == Some(s.scheme.as_slice())
                            })
                    });
                    if valid { Code::Cancel } else { Code::Protocol }
                }
            };
            self.queue(RESET, 0, p, &(code as u32).to_be_bytes())?;
            return Ok(Event::RefusedPush(p));
        }
        let Some(s) = self.streams.get_mut(&id) else { return Ok(Event::Ignored) };
        if s.remote_end { return Err(Error::Stream(id, Code::StreamClosed)); }
        let fields = decoded.ok_or(Error::Stream(id, Code::Calm))?;
        let end = block.end;
        let bad = Error::Stream(id, Code::Protocol);
        let status = if s.response {
            if !end || s.tunnel || fields::validate(fields, Section::Trailers).is_none() {
                return Err(bad);
            }
            None
        } else {
            let info = fields::validate(fields, Section::Response).ok_or(bad)?;
            let status = info.status.ok_or(bad)?;
            if status < 200 {
                if end { return Err(bad); }
                if s.interim >= self.limits.interim { return Err(Error::Stream(id, Code::Calm)); }
                s.interim += 1;
            } else {
                s.response = true;
                s.tunnel = s.connect && status < 300;
                if s.tunnel && info.length.is_some() { return Err(bad); }
                s.no_body = s.head || matches!(status, 204 | 304);
                if !s.no_body {
                    s.response_length = info.length;
                    if info.length.is_some_and(|n| n > self.limits.body) {
                        return Err(Error::Stream(id, Code::Calm));
                    }
                }
            }
            Some(status)
        };
        if end { complete(id, s)?; }
        let fields = fields.iter().map(|f| Field {
            name: f.name.clone(), value: f.value.clone(), form: f.form,
        }).collect();
        self.retire_if_done(id);
        Ok(Event::Fields { id, status, fields, end })
    }
}
