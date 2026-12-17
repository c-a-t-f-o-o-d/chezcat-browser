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
                "detail" => Value::Null,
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
                Ok(entries)
            }
            _ => Ok(Vec::new()),
        }
    }

    pub(super) fn record_mark(&mut self, args: &[Value]) -> Result<Value, String> {
        let Some(Value::String(name)) = args.first() else {
            return Err("Expected a performance mark name.".into());
        };
        if !matches!(args.get(1), None | Some(Value::Undefined | Value::Null)) {
            return Err("Performance mark options are not supported.".into());
        }
        if matches!(name.as_str(), "navigationStart" | "unloadEventStart" | "unloadEventEnd"
            | "redirectStart" | "redirectEnd" | "fetchStart" | "domainLookupStart" | "domainLookupEnd"
            | "connectStart" | "connectEnd" | "secureConnectionStart" | "requestStart" | "responseStart"
            | "responseEnd" | "domLoading" | "domInteractive" | "domContentLoadedEventStart"
            | "domContentLoadedEventEnd" | "domComplete" | "loadEventStart" | "loadEventEnd")
        {
            return Err("Reserved navigation timing mark name.".into());
        }
        let index = self.marks.len();
        if index >= (NODE_BASE - FIRST_MARK) as usize {
            return Err("Performance mark handles exhausted.".into());
        }
        let available = self.retained_limit.saturating_sub(self.retained);
        if name.len() > available {
            return Err("Performance mark storage allowance exhausted.".into());
        }
        self.copies(name.len())?;
        let mut stored = String::new();
        stored.try_reserve_exact(name.len()).map_err(|_| "Cannot store performance mark name.")?;
        stored.push_str(name);
        let remaining = available.checked_sub(stored.capacity())
            .ok_or("Performance mark storage allowance exhausted.")?;
        let (next, added) = retained_storage::grow(&self.marks, 1, remaining)?;
        if let Some(mut next) = next {
            self.copies(index.saturating_mul(std::mem::size_of::<Mark>()))?;
            next.append(&mut self.marks);
            self.marks = next;
        }
        let start = self.clock_ms(Instant::now());
        self.retained += added + stored.capacity();
        self.marks.push(Mark { name: stored, start });
        Ok(Value::Host(FIRST_MARK + index as u32))
    }
}
