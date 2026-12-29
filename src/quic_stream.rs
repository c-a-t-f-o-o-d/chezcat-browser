use super::*;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Send {
    Ready,
    Sending,
    DataSent,
    DataReceived,
    ResetSent,
    ResetReceived,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receive {
    Receiving,
    SizeKnown,
    DataReceived,
    DataRead,
    ResetReceived,
    ResetRead,
}
#[derive(Debug, Clone, Copy)]
pub struct Credit {
    pub connection: u64,
    pub local_bidi: u64,
    pub remote_bidi: u64,
    pub uni: u64,
    pub streams: [u64; 2],
}
impl Credit {
    fn valid(self) -> bool {
        [self.connection, self.local_bidi, self.remote_bidi, self.uni]
            .iter()
            .all(|&x| x <= MAX)
            && self.streams.iter().all(|&x| x <= STREAMS)
    }
    fn initial(self, local: bool, uni: bool) -> u64 {
        if uni {
            self.uni
        } else if local {
            self.local_bidi
        } else {
            self.remote_bidi
        }
    }
}
#[derive(Clone, Default)]
struct Direction {
    limit: u64,
    high: u64,
    final_size: Option<u64>,
    ranges: Vec<(u64, u64)>,
}
impl Direction {
    fn account(&mut self, end: u64, fin: bool, used: &mut u64, max: u64) -> Result<()> {
        check(end <= MAX, Length)?;
        check(!fin || end >= self.high, FinalSize)?;
        if let Some(n) = self.final_size {
            check(end <= n && (!fin || n == end), FinalSize)?
        }
        let delta = end.saturating_sub(self.high);
        check(end <= self.limit && delta <= max - *used, FlowControl)?;
        *used += delta;
        self.high = self.high.max(end);
        if fin {
            self.final_size = Some(end)
        }
        Ok(())
    }
    fn mark(&mut self, start: u64, end: u64, limit: usize, c: &dyn Fn() -> bool) -> Result<()> {
        if start == end {
            return Ok(());
        }
        let mut a = start;
        let mut b = end;
        let mut next = vec![];
        for &(x, y) in &self.ranges {
            poll(c)?;
            if y < a {
                next.push((x, y))
            } else if b < x {
                next.push((a, b));
                a = x;
                b = y
            } else {
                a = a.min(x);
                b = b.max(y)
            }
        }
        next.push((a, b));
        check(next.len() <= limit, Limit)?;
        self.ranges = next;
        Ok(())
    }
    fn complete(&self) -> bool {
        self.final_size
            .is_some_and(|n| n == 0 || self.ranges.first() == Some(&(0, n)))
    }
}
#[derive(Clone)]
struct Stream {
    tx: Direction,
    rx: Direction,
    send: Send,
    recv: Receive,
    fin_ack: bool,
}
#[derive(Debug, Clone, Copy)]
pub enum Event {
    SendData { offset: u64, len: u64, fin: bool },
    ReceiveData { offset: u64, len: u64, fin: bool },
    Ack { offset: u64, len: u64, fin: bool },
    Reset,
    ResetAck,
    PeerReset(u64),
    Read,
    Blocked,
    StopSending,
    SendLimit(u64),
    ReceiveLimit(u64),
}
pub struct Connection {
    role: Role,
    local: Credit,
    peer: Credit,
    streams: BTreeMap<u64, Stream>,
    opened: [[u64; 2]; 2],
    sent: u64,
    received: u64,
    limits: Limits,
}
fn end(off: u64, len: u64) -> Result<u64> {
    off.checked_add(len).filter(|&x| x <= MAX).ok_or(Length)
}
impl Connection {
    pub fn new(role: Role, local: Credit, peer: Credit, limits: Limits) -> Result<Self> {
        check(local.valid() && peer.valid(), Parameter)?;
        Ok(Self {
            role,
            local,
            peer,
            streams: BTreeMap::new(),
            opened: [[0; 2]; 2],
            sent: 0,
            received: 0,
            limits,
        })
    }
    pub fn totals(&self) -> (u64, u64) {
        (self.sent, self.received)
    }
    pub fn grant(&mut self, from_peer: bool, max: u64) -> Result<()> {
        check(max <= MAX, Integer)?;
        let credit = if from_peer {
            &mut self.peer
        } else {
            &mut self.local
        };
        credit.connection = credit.connection.max(max);
        Ok(())
    }
    pub fn grant_streams(&mut self, from_peer: bool, uni: bool, max: u64) -> Result<()> {
        check(max <= STREAMS, StreamLimit)?;
        let credit = if from_peer {
            &mut self.peer
        } else {
            &mut self.local
        };
        let n = &mut credit.streams[uni as usize];
        *n = (*n).max(max);
        Ok(())
    }
    pub fn states(&self, id: u64) -> Option<(Option<Send>, Option<Receive>)> {
        let s = self.streams.get(&id)?;
        let local = id & 1 == self.role as u64;
        Some((
            (local || id & 2 == 0).then_some(s.send),
            (!local || id & 2 == 0).then_some(s.recv),
        ))
    }
    /// Stream IDs implicitly open lower-numbered streams of the same class.
    pub fn event(&mut self, id: u64, event: Event, c: &dyn Fn() -> bool) -> Result<()> {
        use Event::*;
        poll(c)?;
        check(id <= MAX, Integer)?;
        let local = id & 1 == self.role as u64;
        let uni = id & 2 != 0;
        let count = (id >> 2) + 1;
        let incoming = matches!(
            event,
            ReceiveData { .. } | PeerReset(_) | SendLimit(_) | StopSending
        );
        let send_side = !matches!(
            event,
            ReceiveData { .. } | PeerReset(_) | Read | ReceiveLimit(_)
        );
        check(!uni || local == send_side, State)?;
        let opened = &mut self.opened[local as usize][uni as usize];
        if count > *opened {
            check(
                local != incoming && !matches!(event, Ack { .. } | ResetAck | Read),
                State,
            )?;
            let credit = if local { self.peer } else { self.local };
            check(count <= credit.streams[uni as usize], StreamLimit)?;
        }
        check(
            self.streams.contains_key(&id) || self.streams.len() < self.limits.items,
            Limit,
        )?;
        let mut s = self.streams.get(&id).cloned().unwrap_or_else(|| Stream {
            tx: Direction {
                limit: self.peer.initial(!local, uni),
                ..Direction::default()
            },
            rx: Direction {
                limit: self.local.initial(local, uni),
                ..Direction::default()
            },
            send: Send::Ready,
            recv: Receive::Receiving,
            fin_ack: false,
        });
        let (mut sent, mut received) = (self.sent, self.received);
        match event {
            SendData { offset, len, fin } => {
                check(
                    matches!(s.send, Send::Ready | Send::Sending | Send::DataSent),
                    State,
                )?;
                let n = end(offset, len)?;
                s.tx.account(n, fin, &mut sent, self.peer.connection)?;
                s.send = if s.tx.final_size.is_some() {
                    Send::DataSent
                } else {
                    Send::Sending
                }
            }
            Ack { offset, len, fin } => {
                let n = end(offset, len)?;
                check(
                    n <= s.tx.high && (!fin || s.tx.final_size == Some(n)),
                    State,
                )?;
                check(s.send != Send::Ready, State)?;
                if matches!(s.send, Send::Sending | Send::DataSent) {
                    s.tx.mark(offset, n, self.limits.items, c)?;
                    s.fin_ack |= fin;
                    if s.fin_ack && s.tx.complete() {
                        s.send = Send::DataReceived
                    }
                }
            }
            Blocked => {
                check(
                    matches!(s.send, Send::Ready | Send::Sending | Send::DataSent),
                    State,
                )?;
                if s.send == Send::Ready {
                    s.send = Send::Sending
                }
            }
            Reset | StopSending => {
                if matches!(s.send, Send::DataReceived | Send::ResetReceived) {
                    check(matches!(event, StopSending), State)?
                } else {
                    s.tx.final_size = Some(s.tx.high);
                    s.send = Send::ResetSent
                }
            }
            ResetAck => {
                check(
                    matches!(s.send, Send::ResetSent | Send::ResetReceived),
                    State,
                )?;
                s.send = Send::ResetReceived
            }
            ReceiveData { offset, len, fin } => {
                let n = end(offset, len)?;
                s.rx.account(n, fin, &mut received, self.local.connection)?;
                if matches!(s.recv, Receive::Receiving | Receive::SizeKnown) {
                    s.rx.mark(offset, n, self.limits.items, c)?;
                    if s.rx.complete() {
                        s.recv = Receive::DataReceived
                    } else if fin {
                        s.recv = Receive::SizeKnown
                    }
                }
            }
            PeerReset(n) => {
                s.rx.account(n, true, &mut received, self.local.connection)?;
                if !matches!(s.recv, Receive::DataRead | Receive::ResetRead) {
                    s.recv = Receive::ResetReceived;
                    s.rx.ranges.clear()
                }
            }
            Read => {
                s.recv = match s.recv {
                    Receive::DataReceived => Receive::DataRead,
                    Receive::ResetReceived => Receive::ResetRead,
                    _ => return Err(State),
                }
            }
            SendLimit(n) => {
                check(n <= MAX, Integer)?;
                s.tx.limit = s.tx.limit.max(n)
            }
            ReceiveLimit(n) => {
                check(s.recv == Receive::Receiving, State)?;
                check(n <= MAX, Integer)?;
                s.rx.limit = s.rx.limit.max(n)
            }
        }
        *opened = (*opened).max(count);
        self.sent = sent;
        self.received = received;
        self.streams.insert(id, s);
        Ok(())
    }
}
