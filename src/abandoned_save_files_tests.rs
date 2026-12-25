use super::*;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const CHILD: &str = "CHEZCAT_SAVE_HOLDER";
const HELD: &str = "chezcat save holds its files";

/// In a process started by `Holder::start`, the file that process saves.
pub(crate) fn held_target() -> Option<PathBuf> {
    std::env::var_os(CHILD).map(PathBuf::from)
}

/// Called inside a save of the second process. Reports that the save holds
/// its lock and staged file, then waits. The process ends here, with no
/// cleanup, when the first process ends it or goes away.
pub(crate) fn hold() -> ! {
    println!("{HELD}");
    let _ = std::io::stdout().flush();
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    std::process::abort()
}

/// A second process of this program that is in the middle of a save.
pub(crate) struct Holder(Child);

impl Holder {
    /// Runs the test `name` in a second process and returns once its save
    /// holds its files.
    pub(crate) fn start(name: &str, target: &Path) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--no-capture", "--test-threads=1"])
            .env(CHILD, target)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let output = child.stdout.take().unwrap();
        let holder = Self(child);
        let held = BufReader::new(output)
            .lines()
            .map_while(Result::ok)
            .any(|line| line.contains(HELD));
        assert!(held, "the saving process ended before it held its files");
        holder
    }

    /// Ends the process at once, the way an internal failure or a power loss does.
    pub(crate) fn end_abnormally(mut self) {
        self.0.kill().unwrap();
        self.0.wait().unwrap();
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Names in `directory` that contain `part`.
pub(crate) fn names_with(directory: &Path, part: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(part))
        .collect();
    names.sort();
    names
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "chezcat-abandoned-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(windows)]
fn writer_file(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .access_mode(0x4001_0000) // GENERIC_WRITE | DELETE
        .share_mode(0x5) // FILE_SHARE_READ | FILE_SHARE_DELETE
        .open(path)
}

#[test]
fn stage_names_are_a_process_and_a_number_between_the_given_parts() {
    for name in ["profile.txt.tmp-1-0", "profile.txt.tmp-4294967295-00ff00ff00ff00ff", "profile.txt.tmp-7-12345678901234567890"] {
        assert!(is_stage_name(name, "profile.txt.tmp-", ""), "{name}");
    }
    for name in [
        "profile.txt", "profile.txt.tmp", "profile.txt.tmp-", "profile.txt.tmp-1", "profile.txt.tmp-1-",
        "profile.txt.tmp--1", "profile.txt.tmp-1-2-3", "profile.txt.tmp-x-1", "profile.txt.tmp-1-G",
        "profile.txt.tmp-12345678901-1", "profile.txt.tmp-1-123456789012345678901", "profile.txt.tmp-1-0.bak",
        "history.txt.tmp-1-0", "Profile.txt.tmp-1-0", " profile.txt.tmp-1-0",
    ] {
        assert!(!is_stage_name(name, "profile.txt.tmp-", ""), "{name}");
    }
    assert!(is_stage_name(".receipt-812-3.tmp", ".receipt-", ".tmp"));
    for name in [".receipt-test.tmp", ".receipt-812-3", "receipt.json", ".receipt-812-3.tmp.tmp"] {
        assert!(!is_stage_name(name, ".receipt-", ".tmp"), "{name}");
    }
}

#[cfg(windows)]
#[test]
fn a_lock_without_a_holder_is_removed_and_a_held_or_foreign_one_is_kept() {
    let folder = Folder::new();
    let lock = folder.0.join("profile.txt.lock");
    assert!(reclaim_lock(&lock), "an absent lock leaves the name free");

    for content in [&b""[..], b"812\n", b"812\r\n", b"4294967295\n", b"7"] {
        fs::write(&lock, content).unwrap();
        assert!(reclaim_lock(&lock), "{content:?}");
        assert!(!lock.exists(), "{content:?}");
    }
    for content in [&b"foreign lock"[..], b"812 \n", b"-812\n", b"812\n\n", b"12345678901\n", b"0x12\n"] {
        fs::write(&lock, content).unwrap();
        assert!(!reclaim_lock(&lock), "{content:?}");
        assert_eq!(fs::read(&lock).unwrap(), content);
    }
    fs::remove_file(&lock).unwrap();

    let held = writer_file(&lock).unwrap();
    assert!(!reclaim_lock(&lock), "a lock that a writer holds open has a running owner");
    assert!(lock.exists());
    let refused = create_lock(&lock, writer_file).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
    drop(held);
    let taken = create_lock(&lock, writer_file).unwrap();
    drop(taken);

    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    assert!(!reclaim_lock(&lock), "a folder is never removed");
    assert!(lock.is_dir());
}

#[cfg(windows)]
#[test]
fn only_staged_files_without_a_holder_are_removed() {
    let folder = Folder::new();
    let target = folder.0.join("profile.txt");
    fs::write(&target, b"committed").unwrap();
    let kept = ["profile.txt.tmp", "profile.txt.tmp-1-G", "history.txt.tmp-1-0", "profile.txt.lock", "notes.txt"];
    for name in kept {
        fs::write(folder.0.join(name), b"other").unwrap();
    }
    fs::create_dir(folder.0.join("profile.txt.tmp-3-0")).unwrap();
    fs::write(folder.0.join("profile.txt.tmp-1-0"), b"half a profile").unwrap();
    fs::write(folder.0.join("profile.txt.tmp-2-00000000000000ff"), b"").unwrap();
    let held = writer_file(&folder.0.join("profile.txt.tmp-4-0")).unwrap();

    assert_eq!(remove_sibling_stages(&target), 2);
    let mut expected: Vec<String> = kept.iter().map(|name| name.to_string()).collect();
    expected.extend(["profile.txt".to_string(), "profile.txt.tmp-3-0".to_string(), "profile.txt.tmp-4-0".to_string()]);
    expected.sort();
    assert_eq!(names_with(&folder.0, ""), expected);
    assert_eq!(fs::read(&target).unwrap(), b"committed");

    drop(held);
    assert_eq!(remove_sibling_stages(&target), 1);
    assert_eq!(remove_sibling_stages(&target), 0);
    assert_eq!(remove_stages(&folder.0.join("missing"), "a-", ""), 0);
}

#[cfg(windows)]
#[test]
fn the_name_cannot_change_hands_while_a_file_is_checked() {
    // The exclusive open also refuses a rename. The file that is removed is
    // therefore the file that was checked.
    let folder = Folder::new();
    let lock = folder.0.join("profile.txt.lock");
    let moved = folder.0.join("moved");
    fs::write(&lock, b"812\n").unwrap();
    let outcome = remove_unheld(&lock, |_| {
        fs::rename(&lock, &moved).unwrap_err();
        true
    });
    assert_eq!(outcome, Outcome::Removed);
    assert!(!lock.exists() && !moved.exists());
}
