//! Page processes that really start in their containers, and what they reach
//! from there. The test program itself tries the same, so that a refusal
//! means the container and not a mistake of the attempt.
use super::super::tests::{contained, reached_by, serves};
use super::native::*;
use super::*;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::io::{self, BufRead, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::time::Duration;

/// The list with the one capability to reach the internet, S-1-15-3-1.
pub(super) struct Internet { sid: Box<[u8; 16]>, list: Box<Entry> }
#[repr(C)]
struct Entry { sid: Handle, attributes: u32 }

impl Internet {
    pub(super) fn new() -> Self { Self { sid: Box::new([1, 2, 0, 0, 0, 0, 0, 15, 3, 0, 0, 0, 1, 0, 0, 0]), list: Box::new(Entry { sid: null_mut(), attributes: 4 }) } }
    pub(super) fn list(&mut self) -> Handle {
        self.list.sid = (&raw mut *self.sid).cast();
        (&raw mut *self.list).cast()
    }
}

#[repr(C)]
struct Blob { size: u32, bytes: *mut u8 }
#[repr(C)]
struct Security { size: u32, descriptor: Handle, inherit: i32 }

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
    fn CreateEventW(security: *const Security, manual: i32, set: i32, name: *const u16) -> Handle;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn SetHandleInformation(handle: Handle, mask: u32, flags: u32) -> i32;
    fn GetFileType(handle: Handle) -> u32;
    fn GetCurrentProcess() -> Handle;
    fn GetProcessHandleCount(process: Handle, count: *mut u32) -> i32;
    fn DuplicateHandle(from: Handle, handle: Handle, to: Handle, new: *mut Handle, access: u32, inherit: i32, options: u32) -> i32;
    fn QueryInformationJobObject(job: Handle, class: u32, value: *mut c_void, size: u32, needed: Handle) -> i32;
    fn GetFinalPathNameByHandleW(file: Handle, path: *mut u16, size: u32, flags: u32) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: Handle, how: u32, flags: u32, like: Handle) -> Handle;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(key: isize, name: *const u16, options: u32, access: u32, opened: *mut Handle) -> i32;
    fn RegCloseKey(key: Handle) -> i32;
    fn CredReadW(name: *const u16, kind: u32, flags: u32, credential: *mut Handle) -> i32;
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(token: Handle, class: u32, value: *mut c_void, size: u32, needed: *mut u32) -> i32;
}
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(from: *const Blob, name: Handle, more: Handle, reserved: Handle, prompt: Handle, flags: u32, to: *mut Blob) -> i32;
    fn CryptUnprotectData(from: *const Blob, name: Handle, more: Handle, reserved: Handle, prompt: Handle, flags: u32, to: *mut Blob) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(more: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: Handle, menu: Handle, program: Handle, data: Handle) -> Handle;
    fn DestroyWindow(window: Handle) -> i32;
    fn EnumWindows(each: unsafe extern "system" fn(Handle, isize) -> i32, data: isize) -> i32;
    fn PostMessageW(window: Handle, message: u32, first: usize, second: isize) -> i32;
    fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    fn GetWindowTextW(window: Handle, text: *mut u16, size: i32) -> i32;
    fn GetKeyboardType(what: i32) -> i32;
}
#[link(name = "winmm")]
unsafe extern "system" { fn waveInGetNumDevs() -> u32; }
#[link(name = "ws2_32")]
unsafe extern "system" { fn WSAStartup(version: u16, data: *mut [u8; 512]) -> i32; }

pub(in super::super) const TARGETS: &str = "CHEZCAT_TEST_TARGETS";

fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain([0]).collect() }
fn windows(result: i32) -> Result<String, String> { if result != 0 { Ok(String::new()) } else { Err(io::Error::last_os_error().raw_os_error().unwrap().to_string()) } }
fn code(error: io::Error) -> String { error.raw_os_error().map_or(error.to_string(), |code| code.to_string()) }
fn hex(bytes: &[u8]) -> String { bytes.iter().map(|byte| format!("{byte:02x}")).collect() }
fn bytes(hex: &str) -> Vec<u8> { (0..hex.len() / 2).map(|at| u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).unwrap()).collect() }

/// Closes what an attempt has opened.
fn opened(handle: Handle) -> Result<String, String> {
    if handle.is_null() || handle as isize == -1 { return Err(code(io::Error::last_os_error())); }
    // SAFETY: the attempt has just opened it.
    drop(unsafe { OwnedHandle::from_raw_handle(handle) });
    Ok(String::new())
}

unsafe extern "system" fn count_window(_: Handle, count: isize) -> i32 {
    // SAFETY: the caller of the list gives the address of its number.
    unsafe { *(count as *mut u32) += 1; }
    1
}

/// Tries to reach all targets and says on one line each what came of it. Every
/// target belongs to the test. Nothing is changed where an attempt works.
pub(in super::super) fn reach(targets: &str) -> String {
    let target: BTreeMap<&str, &str> = targets.split('|').map(|part| part.split_once('=').unwrap()).collect();
    let number = |name: &str| target[name].parse::<u64>().unwrap();
    let mut lines = Vec::new();
    let mut say = |name: &str, result: Result<String, String>| lines.push(match result { Ok(more) => format!("{name}: yes {more}").trim_end().to_owned(), Err(why) => format!("{name}: no {why}") });
    let (file, folder) = (PathBuf::from(target["file"]), PathBuf::from(target["folder"]));
    say("read a file", std::fs::read(&file).map(|bytes| bytes.len().to_string()).map_err(code));
    say("open a file to write", std::fs::OpenOptions::new().write(true).open(&file).map(|_| String::new()).map_err(code));
    let (new, moved) = (folder.join("new"), folder.join("moved"));
    say("make a file", std::fs::write(&new, "x").map(|()| String::new()).map_err(code));
    say("move a file", std::fs::rename(&new, &moved).map(|()| String::new()).map_err(code));
    say("remove a file", std::fs::remove_file(&moved).map(|()| String::new()).map_err(code));
    say("list a folder", std::fs::read_dir(&folder).map(|_| String::new()).map_err(code));
    say("read the program", std::fs::File::open(std::env::current_exe().unwrap()).map(|_| String::new()).map_err(code));
    let (user, machine) = (0x8000_0001_u32 as i32 as isize, 0x8000_0002_u32 as i32 as isize);
    let (read, set) = (0x2_0019, 0x2);
    for (name, key, path, access) in [("read the registry of the user", user, "Software", read), ("change the registry of the user", user, "Software", set),
        ("read the registry of the computer", machine, "Software\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones", read)] {
        let mut opened = null_mut();
        // SAFETY: the name ends with a zero. An opened key is only closed.
        let result = unsafe { RegOpenKeyExW(key, wide(path).as_ptr(), 0, access, &mut opened) };
        // SAFETY: as above.
        if result == 0 { unsafe { RegCloseKey(opened); } }
        say(name, if result == 0 { Ok(String::new()) } else { Err(result.to_string()) });
    }
    let mut secret = bytes(target["secret"]);
    let (from, mut to, mut credential) = (Blob { size: secret.len() as u32, bytes: secret.as_mut_ptr() }, Blob { size: 0, bytes: null_mut() }, null_mut());
    // SAFETY: the blob is complete, and Windows shows nothing with this flag.
    say("open protected data", windows(unsafe { CryptUnprotectData(&from, null_mut(), null_mut(), null_mut(), null_mut(), 1, &mut to) }));
    // There is no such credential. Whoever may ask hears that, with 1168.
    // SAFETY: the name ends with a zero.
    say("ask for a credential", windows(unsafe { CredReadW(wide("ChezCat test, which nobody saves").as_ptr(), 1, 0, &mut credential) }));
    // SAFETY: the room is larger than what Windows writes.
    say("use the network", match unsafe { WSAStartup(0x202, &mut [0; 512]) } { 0 => Ok(String::new()), code => Err(code.to_string()) });
    for (name, process) in [("parent", "parent"), ("neighbour", "neighbour")] {
        for (right, access) in [("read", 0x10), ("write", 0x28), ("take handles of", 0x40), ("end", 0x1), ("ask about", 0x1000)] {
            // SAFETY: this only opens the process.
            say(&format!("{right} the {name}"), opened(unsafe { OpenProcess(access, 0, number(process) as u32) }));
        }
    }
    say("start a program", std::process::Command::new("C:\\Windows\\System32\\where.exe").arg("/?").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .status().map(|_| String::new()).map_err(code));
    // SAFETY: the name ends with a zero.
    say("open an event by its name", opened(unsafe { OpenEventW(2, 0, wide(target["event"]).as_ptr()) }));
    let window = number("window") as usize as Handle;
    // Message 0 means nothing.
    // SAFETY: Windows checks the number of a window.
    unsafe {
        say("send to a window", windows(PostMessageW(window, 0, 0, 0)));
        // Windows calls this a success, whether the title changes or not.
        SetWindowTextW(window, wide("changed").as_ptr());
        let mut count = 0u32;
        EnumWindows(count_window, (&raw mut count) as isize);
        say("see windows", if count > 0 { Ok(String::new()) } else { Err("0".into()) });
        // SAFETY: no access to the volume but its name.
        say("open a volume", opened(CreateFileW(wide("\\\\.\\C:").as_ptr(), 0, 3, null_mut(), 3, 0, null_mut())));
        say("know the keyboard", windows(GetKeyboardType(0)));
        lines.push(format!("microphones: {}", waveInGetNumDevs()));
    }
    let own = std::env::temp_dir().join("own");
    lines.push(format!("keep a file of its own: {}", std::fs::write(&own, "x").and_then(|()| std::fs::read(&own)).is_ok()));
    lines.push(format!("own folder: {}", own.display()));
    lines.push(format!("variables: {:?}", std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).collect::<std::collections::BTreeSet<_>>()));
    lines.join("\n")
}

/// The title of a window of this thread.
fn title(window: Handle) -> String {
    let mut room = [0u16; 32];
    // SAFETY: the room has the size that is given.
    let length = unsafe { GetWindowTextW(window, room.as_mut_ptr(), 32) };
    String::from_utf16_lossy(&room[..length as usize])
}

/// Everything that a page process could try to reach, for as long as it lives.
struct Targets { folder: PathBuf, _event: OwnedHandle, window: Handle, text: String }

impl Targets {
    fn new(neighbour: u32) -> Self {
        let folder = std::env::temp_dir().join(format!("chezcat-container-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("file");
        std::fs::write(&file, "of the user").unwrap();
        let event = format!("ChezCatTest{}", std::process::id());
        // SAFETY: the names end with a zero, and the handles are kept.
        let (kept, window) = unsafe { (OwnedHandle::from_raw_handle(CreateEventW(null(), 1, 0, wide(&event).as_ptr())),
            CreateWindowExW(0, wide("STATIC").as_ptr(), wide("same").as_ptr(), 0, 0, 0, 1, 1, null_mut(), null_mut(), null_mut(), null_mut())) };
        assert!(!window.is_null());
        let mut word = *b"word";
        let (from, mut to) = (Blob { size: 4, bytes: word.as_mut_ptr() }, Blob { size: 0, bytes: null_mut() });
        // SAFETY: the blob is complete. Windows gives the room of the result, which is small and stays.
        let secret = unsafe {
            assert_ne!(CryptProtectData(&from, null_mut(), null_mut(), null_mut(), null_mut(), 1, &mut to), 0);
            hex(std::slice::from_raw_parts(to.bytes, to.size as usize))
        };
        let text = format!("file={}|folder={}|secret={secret}|parent={}|neighbour={neighbour}|event={event}|window={}",
            file.display(), folder.display(), std::process::id(), window as usize);
        Self { folder, _event: kept, window, text }
    }
}

impl Drop for Targets {
    fn drop(&mut self) {
        // SAFETY: this thread made the window.
        unsafe { DestroyWindow(self.window); }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn answers(text: &str) -> BTreeMap<&str, &str> { text.lines().map(|line| line.split_once(": ").unwrap_or_else(|| panic!("{text}"))).collect() }

#[test]
fn a_page_process_reaches_nothing_by_itself() {
    let neighbour = Contained::start(&serves("silence")).unwrap().process;
    let targets = Targets::new(neighbour.id());
    let (process, said) = reached_by(&targets.text);
    assert_eq!(title(targets.window), "same");
    let (there, here) = (answers(&said), reach(&targets.text));
    assert_eq!(title(targets.window), "changed");
    let here = answers(&here);
    // Each attempt works, or finds nothing to ask for, without a container.
    for (what, result) in &here {
        match *what {
            "ask for a credential" => assert_eq!(*result, "no 1168"),
            "microphones" | "own folder" | "variables" | "keep a file of its own" => {}
            _ => assert!(result.starts_with("yes"), "{what}: {result}"),
        }
    }
    assert_eq!(there.len(), here.len());
    for (what, result) in &there {
        match *what {
            // Any container has the keyboard for windows of its own, and this
            // one has no window. It can name a volume, but reads nothing there.
            "know the keyboard" | "open a volume" => assert!(result.starts_with("yes"), "{what}: {result}"),
            "microphones" => assert_eq!(*result, "0"),
            // A child is blocked, whatever the file allows.
            "start a program" => assert_eq!(*result, "no 367"),
            "own folder" => {}
            // Where the user keeps things is not among them, nor what other programs left there.
            "variables" => assert_eq!(*result, r#"{"CHEZCAT_TEST_PAGE_PROCESS", "CHEZCAT_TEST_TARGETS", "LOCALAPPDATA", "TEMP", "TMP"}"#),
            "keep a file of its own" => assert_eq!(*result, "true"),
            "ask for a credential" => assert!(result.starts_with("no") && *result != "no 1168", "{result}"),
            _ => assert!(result.starts_with("no"), "{what}: {result}"),
        }
    }
    let access = "no 5";
    for what in ["read a file", "open a file to write", "make a file", "list a folder", "read the program", "read the registry of the user", "change the registry of the user",
        "read the parent", "write the parent", "take handles of the parent", "end the parent", "ask about the parent", "read the neighbour", "end the neighbour"] { assert_eq!(there[what], access, "{what}"); }
    assert_eq!(std::fs::read(targets.folder.join("file")).unwrap(), b"of the user");
    // What it keeps for itself goes with it.
    let own = PathBuf::from(there["own folder"]);
    let name = contained(&process).name();
    assert!(own.to_str().unwrap().to_lowercase().contains(&name.text()), "{own:?}");
    assert!(own.exists());
    drop(process);
    assert!(!own.exists() && !own.ancestors().any(|folder| folder.ends_with(name.text()) && folder.exists()));
}

/// The facts of a process that runs, from outside.
#[test]
fn a_page_process_has_an_identity_of_its_own_without_capabilities() {
    let [one, other] = [0, 1].map(|_| Contained::start(&serves("silence")).unwrap().process);
    assert_ne!(one.name(), other.name());
    for process in [&one, &other] {
        let fact = |class: u32| {
            let (mut token, mut room, mut needed) = (null_mut(), [0usize; 64], 0);
            // SAFETY: the handle is open, and the room has the size that is given.
            unsafe {
                assert_ne!(OpenProcessToken(process.handle(), 8, &mut token), 0);
                let token = OwnedHandle::from_raw_handle(token);
                assert_ne!(GetTokenInformation(token.as_raw_handle(), class, room.as_mut_ptr().cast(), 512, &mut needed), 0);
            }
            room
        };
        let (mut limits, mut windows) = (JobLimits::default(), 0u32);
        // SAFETY: each value has the form of its class.
        unsafe {
            assert_ne!(QueryInformationJobObject(process.job(), 9, (&raw mut limits).cast(), size_of::<JobLimits>() as u32, null_mut()), 0);
            assert_ne!(QueryInformationJobObject(process.job(), 4, (&raw mut windows).cast(), 4, null_mut()), 0);
        }
        // One process, which ends without a message, and with its window.
        assert_eq!((limits.flags, limits.processes, windows), (0x2408, 1, 0xff));
        let (container, capabilities, integrity) = (29, 30, 25);
        assert_eq!((fact(container)[0] as u32, fact(capabilities)[0] as u32), (1, 0));
        let label = fact(integrity);
        // The identity of the level follows in the same room. Its last part
        // is the level, and this one is low.
        let low = { let words: Vec<u32> = label.iter().flat_map(|word| [*word as u32, (*word >> 32) as u32]).collect(); words.contains(&0x1000) };
        assert!(low);
    }
}

/// A handle that any child would get without a list. The process has its two
/// pipes, and no file, process or anything else of its window.
#[test]
fn a_page_process_gets_only_its_two_pipes() {
    let open = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
    // SAFETY: the handle is open.
    assert_ne!(unsafe { SetHandleInformation(open.as_raw_handle(), 1, 1) }, 0);
    let started = Contained::start(&serves("silence")).unwrap();
    let mut results = started.results;
    // It does nothing more after it has greeted, so its handles stay.
    super::super::tests::greeted(&mut results);
    let path = |file: Handle| {
        let mut room = [0u16; 1024];
        // SAFETY: the handle is open, and the room has the size that is given.
        let length = unsafe { GetFinalPathNameByHandleW(file, room.as_mut_ptr(), 1024, 0) } as usize;
        String::from_utf16_lossy(&room[..length.min(1024)])
    };
    let (mut count, mut seen, mut pipes, mut files) = (0, 0, 0, Vec::new());
    // SAFETY: the handles are open. A number that is none there gives none here.
    unsafe {
        assert_ne!(GetProcessHandleCount(started.process.handle(), &mut count), 0);
        for number in 1..16_384usize {
            let mut copy = null_mut();
            if DuplicateHandle(started.process.handle(), (number * 4) as Handle, GetCurrentProcess(), &mut copy, 0, 0, 2) == 0 { continue; }
            let copy = OwnedHandle::from_raw_handle(copy);
            seen += 1;
            match GetFileType(copy.as_raw_handle()) {
                1 => files.push(path(copy.as_raw_handle())),
                3 => pipes += 1,
                _ => {}
            }
        }
    }
    assert!(seen > 2 && seen * 10 >= count * 8, "{seen} of {count}");
    // It has made a copy of one.
    assert_eq!(pipes, 3);
    let own = path(open.as_raw_handle());
    assert!(own.ends_with(".exe") && !files.contains(&own), "{files:?}");
    assert!(files.iter().all(|file| file.to_lowercase().contains("\\windows\\")), "{files:?}");
}

#[test]
fn a_start_that_goes_wrong_leaves_neither_a_process_nor_a_container() {
    let program = serves("silence");
    for (fault, why) in [(Fault::NoProfile, "names"), (Fault::NoPipe, "pipe"), (Fault::BrokenIdentity, "os error"), (Fault::NoJob, "os error"), (Fault::OtherJob, "not in its job"),
        (Fault::NoContainer, "in no container"), (Fault::Capability, "has capabilities"), (Fault::Ends, "has ended")] {
        let error = Contained::try_start(&program, Some(fault)).err().unwrap_or_else(|| panic!("{fault:?} started")).to_string();
        assert!(error.contains(why), "{fault:?}: {error}");
    }
    let missing = Program { path: "a program that is missing".into(), ..serves("silence") };
    assert!(Contained::start(&missing).err().unwrap().starts_with("Cannot start the page process: "));
}

/// Whether a container with this name is registered.
fn is_there(name: Name) -> bool { PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Packages").join(name.text()).exists() }

#[test]
fn a_container_goes_with_its_process_however_that_ends() {
    for end in [|process: &Contained| process.kill(), |_: &Contained| ()] {
        let process = Contained::start(&serves("silence")).unwrap().process;
        let name = process.name();
        assert!(is_there(name));
        end(&process);
        drop(process);
        assert!(!is_there(name));
    }
}

#[test]
fn a_window_removes_only_containers_of_windows_that_have_ended() {
    let taken = Profile::of([Name::next()]).unwrap();
    // A name that somebody has is left alone, and the next one is taken.
    let next = Name::next().unwrap();
    let other = Profile::of([Ok(taken.name), Ok(next)]).unwrap();
    assert_eq!(other.name, next);
    assert!(Profile::of([Ok(taken.name)]).is_err());
    assert!(is_there(taken.name));
    // This process had another start, so this one ended long ago.
    let own = Name::next().unwrap();
    let left = Profile::of([Ok(Name { created: own.created - 1, ..own })]).unwrap();
    assert!(left.name.is_left() && !taken.name.is_left() && !other.name.is_left());
    sweep();
    assert!(!is_there(left.name));
    assert!(is_there(taken.name) && is_there(other.name));
    for foreign in ["chezcat.page", "chezcat.page.1.2", "chezcat.page.1.2.3.4", "chezcat.page.01.2.3", "chezcat.page.1.2.G", "chezcat.page.1.2.A", "chezcat.page.+1.2.3", "chezcat.page.100000000.2.3",
        "chezcat.pages.1.2.3", "ChezCat.page.1.2.3", "microsoft.edge.1.2.3"] { assert_eq!(Name::read(foreign), None, "{foreign}"); }
    assert_eq!(Name::read(&taken.name.text()), Some(taken.name));
}

/// What a process does whose work is `network ADDRESS`.
pub(in super::super) fn use_network(address: &str, results: &mut impl Write) {
    let refused = |error: io::Error| format!("{:?} {:?}", error.kind(), error.raw_os_error());
    let connect = |address: &str| TcpStream::connect_timeout(&address.parse().unwrap(), Duration::from_secs(1)).map_or_else(refused, |_| "connected".into());
    writeln!(results, "{}", connect(address)).unwrap();
    // An address that documents use and that nobody has.
    writeln!(results, "{}", connect("192.0.2.1:9")).unwrap();
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else { return writeln!(results, "no listener").unwrap() };
    writeln!(results, "{}", listener.local_addr().unwrap()).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

/// A page process cannot even load the sockets of Windows. If it found another
/// way to them, a container without capabilities would still reach no address,
/// and nobody would reach it.
#[test]
fn a_container_without_capabilities_has_no_network() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    assert!(TcpStream::connect_timeout(&address, Duration::from_secs(5)).is_ok());
    listener.accept().unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut program = serves(&format!("network {address}"));
    // The sockets find their libraries with this.
    program.variables.push(("SystemRoot".into(), std::env::var("SystemRoot").unwrap()));
    let started = Contained::try_start(&program, Some(Fault::WithPackages)).unwrap();
    let mut lines = io::BufReader::new(started.results).lines().map(Result::unwrap).skip_while(|line| !line.contains("page process"));
    let first = lines.next().unwrap();
    assert!(!first.contains("connected"), "{first}");
    // Windows forbids it at once, with 10013, and sends nothing.
    let second = lines.next().unwrap();
    assert_eq!(second, "PermissionDenied Some(10013)");
    let own = lines.next().unwrap();
    if own != "no listener" { assert!(TcpStream::connect_timeout(&own.parse().unwrap(), Duration::from_secs(1)).is_err()); }
    assert_eq!(listener.accept().err().unwrap().kind(), io::ErrorKind::WouldBlock);
}
