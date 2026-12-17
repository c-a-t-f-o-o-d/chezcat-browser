//! Measured navigation data and document-local User Timing marks.
use super::*;
use crate::network_trace::NavigationType;

pub(super) const LEGACY: u32 = 14;
const NAVIGATION: u32 = 15;
// Above singleton handles and below the typed node range.
const FIRST_MARK: u32 = 0x0001_0000;

const LEGACY_KEYS: &[&str] = &["type", "TYPE_NAVIGATE", "TYPE_RELOAD", "TYPE_BACK_FORWARD"];
const NAVIGATION_KEYS: &[&str] = &[
    "entryType", "type", "startTime", "requestStart", "responseStart", "responseEnd",
];
const MARK_KEYS: &[&str] = &["name", "entryType", "startTime", "duration", "detail"];

pub(super) fn handle(object: u32) -> bool {
    matches!(object, LEGACY | NAVIGATION) || (FIRST_MARK..NODE_BASE).contains(&object)
}

pub(super) struct Mark {
    name: String,
    start: f64,
    detail: Value,
}

pub(super) fn validate_mark(args: &[Value], fields: Option<&[(&str, Value)]>)
    -> Result<(), (&'static str, String)>
{
    let Some(Value::String(name)) = args.first() else {
        return Err(("TypeError", "Expected a performance mark name.".into()));
    };
    if fields.is_none() && !matches!(args.get(1), None | Some(Value::Undefined | Value::Null)) {
        return Err(("TypeError", "Performance mark options must be a dictionary.".into()));
    }
    if matches!(name.as_str(), "navigationStart" | "unloadEventStart" | "unloadEventEnd"
        | "redirectStart" | "redirectEnd" | "fetchStart" | "domainLookupStart" | "domainLookupEnd"
        | "connectStart" | "connectEnd" | "secureConnectionStart" | "requestStart" | "responseStart"
        | "responseEnd" | "domLoading" | "domInteractive" | "domContentLoadedEventStart"
        | "domContentLoadedEventEnd" | "domComplete" | "loadEventStart" | "loadEventEnd")
    {
        return Err(("SyntaxError", "Reserved navigation timing mark name.".into()));
    }
    if let Some(fields) = fields {
        for (key, value) in fields {
            if *key == "startTime" && !matches!(value, Value::Undefined)
                && !matches!(value, Value::Number(n) if n.is_finite() && *n >= 0.0)
            {
                return Err(("TypeError", "Expected a finite nonnegative mark start time.".into()));
            }
        }
    }
    Ok(())
}

impl State {
    pub(super) fn performance_keys(&self, object: u32) -> &'static [&'static str] {
        match object {
            LEGACY if self.navigation_timing.is_some() => LEGACY_KEYS,
            NAVIGATION if self.navigation_timing.is_some() => NAVIGATION_KEYS,
            FIRST_MARK..NODE_BASE if ((object - FIRST_MARK) as usize) < self.marks.len() => MARK_KEYS,
            _ => &[],
        }
    }

    pub(super) fn performance_field(&mut self, object: u32, field: &str) -> Result<Value, String> {
        self.work(1)?;
        if !self.performance_keys(object).contains(&field) {
            return Ok(Value::Undefined);
        }
        if object >= FIRST_MARK {
            let index = (object - FIRST_MARK) as usize;
            return Ok(match field {
                "entryType" => Value::String("mark".into()),
                "startTime" => Value::Number(self.marks[index].start),
                "duration" => Value::Number(0.0),
                "detail" => {
                    self.copies(retained_storage::value_bytes(&self.marks[index].detail))?;
                    retained_storage::copy_value(&self.marks[index].detail)?
                }
                "name" => {
                    self.copies(self.marks[index].name.len())?;
                    Value::String(self.marks[index].name.clone())
                }
                _ => Value::Undefined,
            });
        }
        let Some(timing) = self.navigation_timing else { return Ok(Value::Undefined); };
        let (code, label) = match timing.kind {
            NavigationType::Navigate => (0.0, "navigate"),
            NavigationType::Reload => (1.0, "reload"),
            NavigationType::BackForward => (2.0, "back_forward"),
        };
        // No redirect details, speculative end times or additional clock precision.
        Ok(match field {
            "TYPE_NAVIGATE" => Value::Number(0.0),
            "TYPE_RELOAD" => Value::Number(1.0),
            "TYPE_BACK_FORWARD" => Value::Number(2.0),
            "type" if object == LEGACY => Value::Number(code),
            "type" => Value::String(label.into()),
            "entryType" => Value::String("navigation".into()),
            "startTime" => Value::Number(0.0),
            name => timing.value("navigationStart")
                .and_then(|origin| timing.value(name)?.checked_sub(origin))
                .map_or(Value::Undefined, |offset| Value::Number(offset as f64)),
        })
    }

    pub(super) fn entries_by_type(&mut self, args: &[Value]) -> Result<Vec<Value>, String> {
        let Some(Value::String(kind)) = args.first() else {
            return Err("Expected a performance entry type.".into());
        };
        match kind.as_str() {
            "navigation" if self.navigation_timing.is_some() => Ok(vec![Value::Host(NAVIGATION)]),
            "mark" => {
                let count = self.marks.len();
                self.work(count)?;
                self.copies(count.saturating_mul(std::mem::size_of::<Value>()))?;
                let mut entries = Vec::new();
                entries.try_reserve_exact(count).map_err(|_| "Cannot reserve performance entries.")?;
                entries.extend((0..count).map(|index| Value::Host(FIRST_MARK + index as u32)));
                // Explicit start times can arrive out of order. Break ties by insertion.
                if !self.marks.windows(2).all(|pair| pair[0].start <= pair[1].start) {
                    self.work(count.saturating_mul(count.ilog2() as usize + 1))?;
                    entries.sort_unstable_by(|a, b| {
                        let (Value::Host(a), Value::Host(b)) = (a, b) else { unreachable!() };
                        self.marks[(*a - FIRST_MARK) as usize].start
                            .partial_cmp(&self.marks[(*b - FIRST_MARK) as usize].start)
                            .expect("finite mark times").then_with(|| a.cmp(b))
                    });
                }
                Ok(entries)
            }
            _ => Ok(Vec::new()),
        }
    }

    pub(super) fn record_mark(&mut self, args: &[Value], fields: Option<&[(&str, Value)]>) -> Result<Value, String> {
        let Some(Value::String(name)) = args.first() else {
            return Err("Expected a performance mark name.".into());
        };
        let mut start = None;
        let mut detail = &Value::Null;
        for (key, value) in fields.into_iter().flatten() {
            match (*key, value) {
                ("startTime", Value::Number(time)) => start = Some(*time),
                ("detail", v) if !matches!(v, Value::Undefined) => detail = v,
                _ => {}
            }
        }
        let index = self.marks.len();
        if index >= (NODE_BASE - FIRST_MARK) as usize {
            return Err("Performance mark handles exhausted.".into());
        }
        let available = self.retained_limit.saturating_sub(self.retained);
        let payload = retained_storage::value_bytes(detail);
        if name.len().saturating_add(payload) > available {
            return Err("Performance mark storage allowance exhausted.".into());
        }
        self.copies(name.len().saturating_add(payload))?;
        let detail = retained_storage::copy_value(detail)?;
        let mut stored = String::new();
        stored.try_reserve_exact(name.len()).map_err(|_| "Cannot store performance mark name.")?;
        stored.push_str(name);
        let used = stored.capacity().saturating_add(retained_storage::value_bytes(&detail));
        let remaining = available.checked_sub(used)
            .ok_or("Performance mark storage allowance exhausted.")?;
        let (next, added) = retained_storage::grow(&self.marks, 1, remaining)?;
        if let Some(mut next) = next {
            self.copies(index.saturating_mul(std::mem::size_of::<Mark>()))?;
            next.append(&mut self.marks);
            self.marks = next;
        }
        let start = start.unwrap_or_else(|| self.clock_ms(Instant::now()));
        self.retained += added + used;
        self.marks.push(Mark { name: stored, start, detail });
        Ok(Value::Host(FIRST_MARK + index as u32))
    }
}
