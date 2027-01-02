//! The files that a page needs from the disk, for a page in its page process.
//! That process opens none itself. It asks here, and a function of the window
//! answers. A page waits for the answer, so it does not go through the thread
//! that draws the window. The rules of the local time come this way too.
//!
//! The window looks only into folders of documents that it has given to this
//! process, and reads only the installed fonts of its own list.
use super::page_process::lines::{self, Link};
use crate::fonts::{FontFile, FontLetters, SystemFonts};
use crate::navigation;
use crate::scripting::script_timezone::Year;
use crate::wire::Wire;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicU64, Ordering}, mpsc, Mutex, PoisonError};

#[derive(Debug)]
enum Question {
    /// The real place of a file of the document in this folder.
    Place { file: PathBuf, folder: PathBuf },
    /// An installed font, by its number in the list, or the characters in it.
    Font(usize),
    Letters(usize),
    /// The fonts that the browser has read already.
    Installed,
    /// The rules of the local time in a year.
    Year(u16),
}
crate::wire::wire!(enum Question { Place { file, folder }, Font(number), Letters(number), Installed, Year(year) });

enum Answer { Place(Result<PathBuf, String>), Font(Option<FontFile>), Letters(Option<FontLetters>), Installed(SystemFonts), Year(Option<Year>) }
crate::wire::wire!(enum Answer { Place(place), Font(font), Letters(letters), Installed(fonts), Year(rules) });

const GONE: &str = "The window has gone.";

/// Who waits for the answer with a number.
static WAITING: Mutex<BTreeMap<u64, mpsc::Sender<Answer>>> = Mutex::new(BTreeMap::new());

fn waiting() -> std::sync::MutexGuard<'static, BTreeMap<u64, mpsc::Sender<Answer>>> { WAITING.lock().unwrap_or_else(PoisonError::into_inner) }

/// Whether this is a page process, which opens no file.
pub(crate) fn away() -> bool { lines::to_window().is_some() }

fn ask(question: &Question) -> Option<Answer> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let window = lines::to_window()?;
    let number = LAST.fetch_add(1, Ordering::Relaxed);
    let (answer, answered) = mpsc::channel();
    waiting().insert(number, answer);
    window.post(lines::FILES, |out| { number.write(out); question.write(out); });
    // Without its window this process ends.
    answered.recv().ok()
}

/// The real place of a file that a document names, which has to be in the
/// folder of the document.
pub(crate) fn place(file: &Path, folder: &Path) -> Result<PathBuf, String> {
    if !away() { return navigation::file_in_folder(file, folder); }
    match ask(&Question::Place { file: file.into(), folder: folder.into() }) { Some(Answer::Place(place)) => place, _ => Err(GONE.into()) }
}

/// For a page process: an installed font of the list, or its characters.
pub(crate) fn font(number: usize) -> Option<FontFile> {
    match ask(&Question::Font(number)) { Some(Answer::Font(font)) => font, _ => None }
}

pub(crate) fn letters(number: usize) -> Option<FontLetters> {
    match ask(&Question::Letters(number)) { Some(Answer::Letters(letters)) => letters, _ => None }
}

/// For a page process: the installed fonts as its window has them now.
pub(crate) fn installed() -> Option<SystemFonts> {
    match ask(&Question::Installed) { Some(Answer::Installed(fonts)) => Some(fonts), _ => None }
}

/// For a page process: the rules of the local time in a year.
pub(crate) fn year(number: u16) -> Option<Year> {
    match ask(&Question::Year(number)) { Some(Answer::Year(rules)) => rules, _ => None }
}

/// The window side. It believes no folder that a page names.
fn answer(way: &Link, question: Question) -> Answer {
    match question {
        Question::Place { file, folder } if way.owns_folder(&folder) => Answer::Place(navigation::file_in_folder(&file, &folder)),
        Question::Place { .. } => Answer::Place(Err(navigation::OUTSIDE.into())),
        Question::Font(number) => Answer::Font(FontFile::read(number)),
        Question::Letters(number) => Answer::Letters(FontLetters::read(number)),
        Question::Year(number) => Answer::Year(crate::scripting::script_timezone::year(number)),
        Question::Installed => Answer::Installed(SystemFonts::newest()),
    }
}

/// Hears the questions in the window, and the answers in a page process.
pub(super) fn hear(link: &Link) {
    if away() {
        link.hear(lines::FILES, |input| {
            let (number, answer) = (u64::read(input)?, Answer::read(input)?);
            if let Some(waits) = waiting().remove(&number) { let _ = waits.send(answer); }
            Ok(())
        });
        return;
    }
    let way = link.clone();
    link.hear(lines::FILES, move |input| {
        let (number, question) = (u64::read(input)?, Question::read(input)?);
        let fonts = !matches!(question, Question::Place { .. } | Question::Year(_));
        let work = { let way = way.clone(); move || {
            let answer = answer(&way, question);
            way.post(lines::FILES, |out| { number.write(out); answer.write(out); });
        } };
        // A font is large, and the other messages of the page go on meanwhile.
        if fonts { let _ = std::thread::Builder::new().name("page-font".into()).spawn(work); } else { work(); }
        Ok(())
    });
}

#[cfg(test)]
#[path = "page_files_tests.rs"]
mod tests;
