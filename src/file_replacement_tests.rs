use super::*;
use std::fs::File;
use std::path::Path;

/// Another program that has a file open for a time, the way a virus scanner
/// does. It shares the file with everyone.
pub(crate) struct Reader(Option<std::thread::JoinHandle<()>>);

impl Reader {
    pub(crate) fn of(path: &Path, time: Duration) -> Self {
        let file = File::open(path).unwrap();
        Self(Some(std::thread::spawn(move || { std::thread::sleep(time); drop(file); })))
    }
    pub(crate) fn end(mut self) { self.0.take().unwrap().join().unwrap(); }
}

/// Short for a person, long for a program that only looks at a small file.
pub(crate) const MOMENT: Duration = Duration::from_millis(60);
