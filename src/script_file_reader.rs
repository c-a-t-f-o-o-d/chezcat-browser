//! Document-side identity and trusted event dispatch for Window FileReader.
use super::{Bridge, Value, retained_storage};

const BASE: u32 = 0xc900_0000;
const END: u32 = 0xca00_0000;

pub(super) struct Readers {
    owners: Vec<u32>,
}

impl Default for Readers {
    fn default() -> Self {
        Self { owners: Vec::new() }
    }
}

impl Readers {
    pub(super) fn len(&self) -> usize {
        self.owners.len()
    }

    pub(super) fn handles(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.owners.len()).map(|index| BASE + index as u32)
    }
}

impl Bridge<'_> {
    pub(super) fn file_reader_owner(&self, handle: u32) -> Option<u32> {
        let index = handle.checked_sub(BASE)?;
        self.state.file_readers.owners.get(index as usize).copied()
    }

    pub(super) fn create_file_reader(&mut self, owner: u32) -> Result<Value, String> {
        if self.event_target_count_refused(1) {
            return Err("FileReader EventTarget allowance exhausted.".into());
        }
        let index = u32::try_from(self.state.file_readers.len())
            .map_err(|_| "FileReader identity space exhausted.")?;
        let handle = BASE.checked_add(index).filter(|id| *id < END)
            .ok_or("FileReader identity space exhausted.")?;
        let available = self.state.retained_limit.saturating_sub(self.state.retained);
        let (replacement, added) = retained_storage::grow(&self.state.file_readers.owners, 1, available)?;
        self.state.work(1)?;
        if let Some(mut owners) = replacement {
            self.state.copies(self.state.file_readers.len() * std::mem::size_of::<u32>())?;
            owners.append(&mut self.state.file_readers.owners);
            self.state.file_readers.owners = owners;
        }
        self.state.file_readers.owners.push(owner);
        self.state.retained += added;
        Ok(Value::Host(handle))
    }

    pub(super) fn file_reader_handler_event(&self, handle: u32, property: &str) -> Option<&'static str> {
        self.file_reader_owner(handle)?;
        match property {
            "onloadstart" => Some("loadstart"),
            "onprogress" => Some("progress"),
            "onload" => Some("load"),
            "onabort" => Some("abort"),
            "onerror" => Some("error"),
            "onloadend" => Some("loadend"),
            _ => None,
        }
    }

    pub(super) fn begin_file_reader_event(
        &mut self, target: u32, name: &'static str, loaded: usize, total: usize,
    ) -> Result<usize, String> {
        let owner = self.file_reader_owner(target).ok_or("FileReader event target is invalid.")?;
        let args = [Value::String(name.into())];
        let value = self.construct_progress_event(owner, &args, Some(&[
            ("lengthComputable", Value::Bool(true)),
            ("loaded", Value::Number(loaded as f64)),
            ("total", Value::Number(total as f64)),
        ]))?;
        let Value::Host(event) = value else { unreachable!() };
        let token = match self.begin_synthetic_dispatch(target, &[Value::Host(event)]) {
            Ok(token) => token,
            Err(error) => {
                self.rollback_base_event(event)?;
                return Err(error);
            }
        };
        let id = self.created_event_index(event).unwrap();
        self.state.created_events[id].trusted = true;
        Ok(token)
    }
}
