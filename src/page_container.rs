//! The container of a page process. Windows starts the process in an app
//! container without capabilities, without what every app package may read, in
//! a job of its own, and with nothing but its two pipes. What it may not reach
//! by itself, it has to ask of the window.
//!
//! A container has to be registered before a process can start in it. Each
//! process has one of its own, so that no page process can reach another one,
//! and it is removed when the process has ended. The name says which window
//! registered it, so that the next one removes what a crash has left.
use std::fs::File;
use std::path::PathBuf;

/// What a page process is started with. It gets no other variable.
pub(super) struct Program { pub(super) path: PathBuf, pub(super) arguments: Vec<String>, pub(super) variables: Vec<(String, String)> }

/// A process that runs, and the ends of its pipes: for orders, and for results.
pub(super) struct Started { pub(super) process: Contained, pub(super) orders: File, pub(super) results: File }

#[cfg(windows)]
pub(super) use native::{settle, Contained};
#[cfg(not(windows))]
pub(super) use plain::{settle, Contained};

#[cfg(all(test, windows))]
#[path = "page_container_tests.rs"]
pub(super) mod tests;

#[cfg(windows)]
mod native {
    use super::{Program, Started};
    use std::ffi::{c_void, OsStr};
    use std::fs::File;
    use std::io;
    use std::os::windows::{ffi::OsStrExt, io::{AsRawHandle, FromRawHandle, OwnedHandle}};
    use std::ptr::{null, null_mut};
    use std::sync::{atomic::{AtomicU64, Ordering}, Condvar, Mutex, Once, PoisonError};

    pub(super) type Handle = *mut c_void;

    #[repr(C)]
    struct SecurityCapabilities { container: Handle, capabilities: Handle, count: u32, reserved: u32 }
    #[repr(C)]
    struct StartupInfo {
        size: u32, reserved: *mut u16, desktop: *mut u16, title: *mut u16,
        x: u32, y: u32, width: u32, height: u32, columns: u32, rows: u32, fill: u32, flags: u32,
        show: u16, more: u16, data: Handle, input: Handle, output: Handle, error: Handle, attributes: Handle,
    }
    #[repr(C)]
    struct ProcessInformation { process: Handle, thread: Handle, process_id: u32, thread_id: u32 }
    #[repr(C)]
    #[derive(Default)]
    pub(super) struct JobLimits {
        process_time: i64, job_time: i64, pub(super) flags: u32, least_memory: usize, most_memory: usize,
        pub(super) processes: u32, affinity: usize, priority: u32, scheduling: u32,
        transfers: [u64; 6], process_memory: usize, job_memory: usize, process_peak: usize, job_peak: usize,
    }
    const _: [(); 24] = [(); size_of::<SecurityCapabilities>()];
    const _: [(); 112] = [(); size_of::<StartupInfo>()];
    const _: [(); 24] = [(); size_of::<ProcessInformation>()];
    const _: [(); 144] = [(); size_of::<JobLimits>()];

    #[link(name = "userenv")]
    unsafe extern "system" {
        fn CreateAppContainerProfile(name: *const u16, shown: *const u16, description: *const u16, capabilities: Handle, count: u32, sid: *mut Handle) -> i32;
        fn DeleteAppContainerProfile(name: *const u16) -> i32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn FreeSid(sid: Handle) -> Handle;
        fn EqualSid(one: Handle, other: Handle) -> i32;
        fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
        fn GetTokenInformation(token: Handle, class: u32, value: *mut c_void, size: u32, needed: *mut u32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn InitializeProcThreadAttributeList(list: Handle, count: u32, flags: u32, size: *mut usize) -> i32;
        fn UpdateProcThreadAttribute(list: Handle, flags: u32, attribute: usize, value: *const c_void, size: usize, old: Handle, old_size: Handle) -> i32;
        fn DeleteProcThreadAttributeList(list: Handle);
        fn CreateProcessW(program: *const u16, line: *mut u16, process: Handle, thread: Handle, inherit: i32, flags: u32,
            variables: *const u16, folder: *const u16, startup: *const StartupInfo, started: *mut ProcessInformation) -> i32;
        fn CreatePipe(read: *mut Handle, write: *mut Handle, security: Handle, size: u32) -> i32;
        fn SetHandleInformation(handle: Handle, mask: u32, flags: u32) -> i32;
        fn CreateJobObjectW(security: Handle, name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, class: u32, value: *const c_void, size: u32) -> i32;
        fn IsProcessInJob(process: Handle, job: Handle, result: *mut i32) -> i32;
        fn TerminateJobObject(job: Handle, code: u32) -> i32;
        fn TerminateProcess(process: Handle, code: u32) -> i32;
        fn ResumeThread(thread: Handle) -> u32;
        fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
        fn GetCurrentProcess() -> Handle;
        fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
        fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
        fn GetProcessTimes(process: Handle, created: *mut u64, ended: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
        fn GetSystemDirectoryW(path: *mut u16, size: u32) -> u32;
    }

    const PIPE_ROOM: u32 = 64 * 1024;
    const INHERIT: u32 = 1;
    // Attributes of a start.
    const HANDLES: usize = 0x0002_0002;
    const CAPABILITIES: usize = 0x0002_0009;
    const JOBS: usize = 0x0002_000d;
    const CHILDREN: usize = 0x0002_000e;
    const PACKAGES: usize = 0x0002_000f;
    // Flags of a start.
    const SUSPENDED: u32 = 0x4;
    const DETACHED: u32 = 0x8;
    const UNICODE_VARIABLES: u32 = 0x400;
    const EXTENDED: u32 = 0x8_0000;
    const USE_HANDLES: u32 = 0x100;
    // Limits of a job.
    const ONE_PROCESS: u32 = 0x8;
    const DIE_SILENTLY: u32 = 0x400;
    const END_WITH_JOB: u32 = 0x2000;
    /// No windows of others, clipboard, display settings, desktops, global
    /// names, settings of the system, and no end of the session.
    const ALL_WINDOW_LIMITS: u32 = 0xff;
    // Facts of a token.
    const TOKEN_QUERY: u32 = 8;
    const IS_CONTAINER: u32 = 29;
    const TOKEN_CAPABILITIES: u32 = 30;
    const CONTAINER: u32 = 31;

    const ALREADY_EXISTS: i32 = 0x8007_00b7_u32 as i32;
    const NO_SUCH_PROCESS: i32 = 87;
    const STILL_RUNS: u32 = 259;

    fn wide(text: impl AsRef<OsStr>) -> Vec<u16> { text.as_ref().encode_wide().chain([0]).collect() }

    fn done(result: i32) -> io::Result<()> { if result == 0 { Err(io::Error::last_os_error()) } else { Ok(()) } }

    /// Takes a handle that a call has just made.
    fn owned(handle: Handle) -> io::Result<OwnedHandle> {
        if handle.is_null() { return Err(io::Error::last_os_error()); }
        // SAFETY: the handle is new, and only this has it.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    /// When a process started, and whether it still runs.
    fn life(process: Handle) -> io::Result<(u64, bool)> {
        let (mut created, mut ended, mut kernel, mut user, mut code) = (0, 0, 0, 0, 0);
        // SAFETY: the handle is open, and all results have room.
        unsafe {
            done(GetProcessTimes(process, &mut created, &mut ended, &mut kernel, &mut user))?;
            done(GetExitCodeProcess(process, &mut code))?;
        }
        Ok((created, code == STILL_RUNS))
    }

    /// The name of a container: the process that registered it, when that
    /// started, and a number.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) struct Name { pub(super) process: u32, pub(super) created: u64, pub(super) number: u64 }

    /// Folders of containers have their names in small letters.
    const PREFIX: &str = "chezcat.page.";

    impl Name {
        pub(super) fn next() -> io::Result<Self> {
            static LAST: AtomicU64 = AtomicU64::new(0);
            // SAFETY: this names the process itself and needs no end.
            let (created, _) = life(unsafe { GetCurrentProcess() })?;
            Ok(Self { process: std::process::id(), created, number: LAST.fetch_add(1, Ordering::Relaxed) })
        }

        pub(super) fn text(self) -> String { format!("{PREFIX}{:x}.{:x}.{:x}", self.process, self.created, self.number) }

        /// Only a name that this program writes.
        pub(super) fn read(text: &str) -> Option<Self> {
            let mut parts = text.strip_prefix(PREFIX)?.split('.').map(|part| u64::from_str_radix(part, 16).ok());
            let name = Self { process: parts.next()??.try_into().ok()?, created: parts.next()??, number: parts.next()?? };
            (name.text() == text).then_some(name)
        }

        /// Whether the process that registered this has ended. When Windows
        /// does not tell, it has not.
        pub(super) fn is_left(self) -> bool {
            const QUERY: u32 = 0x1000;
            // SAFETY: this only opens a process, or fails.
            match owned(unsafe { OpenProcess(QUERY, 0, self.process) }) {
                Ok(process) => life(process.as_raw_handle()).is_ok_and(|(created, runs)| created != self.created || !runs),
                Err(error) => error.raw_os_error() == Some(NO_SUCH_PROCESS),
            }
        }

        pub(super) fn remove(self) -> bool {
            // SAFETY: the text ends with a zero.
            unsafe { DeleteAppContainerProfile(wide(self.text()).as_ptr()) >= 0 }
        }
    }

    /// A container that is registered for as long as this lives.
    pub(super) struct Profile { pub(super) name: Name, sid: Handle }

    // SAFETY: the identity is memory that nobody changes, and any thread may free it.
    unsafe impl Send for Profile {}
    // SAFETY: as above.
    unsafe impl Sync for Profile {}

    impl Profile {
        fn new() -> io::Result<Self> { Self::of(std::iter::repeat_with(Name::next).take(8)) }

        /// Registers the first name that nobody has. One that is registered
        /// already is not this one's, so it is left alone.
        pub(super) fn of(names: impl IntoIterator<Item = io::Result<Name>>) -> io::Result<Self> {
            for name in names {
                let name = name?;
                let (text, shown, mut sid) = (wide(name.text()), wide("ChezCat page"), null_mut());
                // SAFETY: the texts end with a zero, and there are no capabilities.
                let result = unsafe { CreateAppContainerProfile(text.as_ptr(), shown.as_ptr(), shown.as_ptr(), null_mut(), 0, &mut sid) };
                if result >= 0 && !sid.is_null() { return Ok(Self { name, sid }); }
                if result != ALREADY_EXISTS { return Err(io::Error::other(format!("Windows did not register a container ({result:#010x})."))); }
            }
            Err(io::Error::other("The names of containers are taken."))
        }
    }

    impl Drop for Profile {
        fn drop(&mut self) {
            // What stays is removed by the next window.
            self.name.remove();
            // SAFETY: Windows made the identity for this value.
            unsafe { FreeSid(self.sid); }
        }
    }

    /// Removes the containers of windows that ended without doing it.
    pub(super) fn sweep() {
        let Some(folder) = std::env::var_os("LOCALAPPDATA") else { return };
        let Ok(folders) = std::fs::read_dir(std::path::Path::new(&folder).join("Packages")) else { return };
        for name in folders.flatten().filter_map(|entry| Name::read(entry.file_name().to_str()?)) {
            if name.is_left() { name.remove(); }
        }
    }

    /// The list of attributes of a start. What it points to has to live longer.
    struct Attributes(Vec<usize>);

    impl Attributes {
        fn new(count: u32) -> io::Result<Self> {
            let mut size = 0;
            // SAFETY: without a list this tells the size that one needs.
            unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size); }
            let mut room = vec![0usize; size.div_ceil(size_of::<usize>())];
            // SAFETY: the room has the size that Windows asked for.
            done(unsafe { InitializeProcThreadAttributeList(room.as_mut_ptr().cast(), count, 0, &mut size) })?;
            Ok(Self(room))
        }

        fn set<T>(&mut self, attribute: usize, value: &T) -> io::Result<()> {
            // SAFETY: the list is ready, and the caller keeps the value until the start.
            done(unsafe { UpdateProcThreadAttribute(self.0.as_mut_ptr().cast(), 0, attribute, (&raw const *value).cast(), size_of::<T>(), null_mut(), null_mut()) })
        }
    }

    impl Drop for Attributes {
        // SAFETY: the list was made ready in `new`.
        fn drop(&mut self) { unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) } }
    }

    fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
        let (mut read, mut write) = (null_mut(), null_mut());
        // SAFETY: both results have room.
        done(unsafe { CreatePipe(&mut read, &mut write, null_mut(), PIPE_ROOM) })?;
        Ok((owned(read)?, owned(write)?))
    }

    fn job() -> io::Result<OwnedHandle> {
        // SAFETY: the job has no name and the usual owner.
        let job = owned(unsafe { CreateJobObjectW(null_mut(), null()) })?;
        let (limits, all) = (JobLimits { flags: ONE_PROCESS | DIE_SILENTLY | END_WITH_JOB, processes: 1, ..JobLimits::default() }, ALL_WINDOW_LIMITS);
        let (extended, windows) = (9, 4);
        // SAFETY: each value has the form of its class.
        unsafe {
            done(SetInformationJobObject(job.as_raw_handle(), extended, (&raw const limits).cast(), size_of::<JobLimits>() as u32))?;
            done(SetInformationJobObject(job.as_raw_handle(), windows, (&raw const all).cast(), size_of::<u32>() as u32))?;
        }
        Ok(job)
    }

    /// What a token says about one thing.
    fn fact(token: &OwnedHandle, class: u32) -> io::Result<[usize; 64]> {
        let (mut room, mut needed) = ([0usize; 64], 0);
        // SAFETY: the room has the size that is given.
        done(unsafe { GetTokenInformation(token.as_raw_handle(), class, room.as_mut_ptr().cast(), size_of_val(&room) as u32, &mut needed) })?;
        Ok(room)
    }

    /// Something that goes wrong in a test.
    #[cfg(test)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum Fault { NoProfile, NoPipe, BrokenIdentity, NoJob, OtherJob, NoContainer, Capability, Ends, WithPackages }

    /// A process in its container.
    pub(in super::super) struct Contained { process: OwnedHandle, job: OwnedHandle, profile: Option<Profile> }

    impl Contained {
        pub(in super::super) fn start(program: &Program) -> Result<Started, String> {
            static SWEEP: Once = Once::new();
            SWEEP.call_once(|| { let _ = std::thread::Builder::new().name("page-containers".into()).spawn(sweep); });
            Self::try_start(program, #[cfg(test)] None).map_err(|error| format!("Cannot start the page process: {error}"))
        }

        pub(super) fn try_start(program: &Program, #[cfg(test)] fault: Option<Fault>) -> io::Result<Started> {
            #[cfg(test)]
            let wrong = |this: Fault| fault == Some(this);
            #[cfg(test)]
            if wrong(Fault::NoProfile) { return Profile::of([]).map(|_| unreachable!("there is no name")); }
            let profile = Profile::new()?;
            #[cfg(test)]
            if wrong(Fault::NoPipe) { return Err(io::Error::other("There is no pipe.")); }
            let ((input, orders), (results, output)) = (pipe()?, pipe()?);
            let handles = [input.as_raw_handle(), output.as_raw_handle()];
            for handle in handles {
                // SAFETY: the handle is open.
                done(unsafe { SetHandleInformation(handle, INHERIT, INHERIT) })?;
            }
            let job = job()?;
            let container = SecurityCapabilities { container: profile.sid, capabilities: null_mut(), count: 0, reserved: 0 };
            let (yes, jobs) = (1u32, [job.as_raw_handle()]);
            #[cfg(test)]
            let (broken, other, mut internet) = ([0xffu8; 68], self::job()?, super::tests::Internet::new());
            #[cfg(test)]
            let container = SecurityCapabilities {
                container: if wrong(Fault::BrokenIdentity) { broken.as_ptr().cast_mut().cast() } else { container.container },
                capabilities: if wrong(Fault::Capability) { internet.list() } else { null_mut() }, count: wrong(Fault::Capability).into(), ..container };
            #[cfg(test)]
            let jobs = if wrong(Fault::NoJob) { [handles[0]] } else if wrong(Fault::OtherJob) { [other.as_raw_handle()] } else { jobs };
            let mut attributes = Attributes::new(5)?;
            attributes.set(HANDLES, &handles)?;
            attributes.set(JOBS, &jobs)?;
            #[cfg(test)]
            let contained = !wrong(Fault::NoContainer);
            #[cfg(not(test))]
            let contained = true;
            if contained {
                attributes.set(CAPABILITIES, &container)?;
                // Neither what all app packages may use, nor a child.
                #[cfg(test)]
                let without = u32::from(!wrong(Fault::WithPackages));
                #[cfg(not(test))]
                let without = yes;
                attributes.set(PACKAGES, &without)?;
                attributes.set(CHILDREN, &yes)?;
            }
            let startup = StartupInfo { size: size_of::<StartupInfo>() as u32, reserved: null_mut(), desktop: null_mut(), title: null_mut(),
                x: 0, y: 0, width: 0, height: 0, columns: 0, rows: 0, fill: 0, flags: USE_HANDLES, show: 0, more: 0, data: null_mut(),
                input: handles[0], output: handles[1], error: null_mut(), attributes: attributes.0.as_mut_ptr().cast() };
            let path = wide(&program.path);
            let mut line = vec![u16::from(b'"')];
            line.extend(program.path.as_os_str().encode_wide());
            line.extend(wide(program.arguments.iter().fold("\"".to_owned(), |line, argument| line + " " + argument)));
            let folder = system_folder()?;
            let variables = variables(program)?;
            let mut started = ProcessInformation { process: null_mut(), thread: null_mut(), process_id: 0, thread_id: 0 };
            // SAFETY: every text ends with a zero, and everything that the
            // attributes point to lives until the end of this function.
            done(unsafe { CreateProcessW(path.as_ptr(), line.as_mut_ptr(), null_mut(), null_mut(), 1, SUSPENDED | DETACHED | UNICODE_VARIABLES | EXTENDED,
                variables.as_ptr(), folder.as_ptr(), &startup, &mut started) })?;
            drop(attributes);
            let (process, thread) = (owned(started.process)?, owned(started.thread)?);
            let contained = Self { process, job, profile: Some(profile) };
            #[cfg(test)]
            if wrong(Fault::Ends) { contained.kill(); wait(&contained.process); }
            // The process has not run yet. It does only when all of this is so.
            contained.check()?;
            // SAFETY: the thread is the one of the new process.
            if unsafe { ResumeThread(thread.as_raw_handle()) } != 1 { return Err(io::Error::other("The new process did not wait.")); }
            Ok(Started { process: contained, orders: File::from(orders), results: File::from(results) })
        }

        /// Whether Windows did what the start asked for.
        fn check(&self) -> io::Result<()> {
            let wrong = |what: &str| Err(io::Error::other(format!("The new process {what}.")));
            let (process, mut token, mut inside) = (self.process.as_raw_handle(), null_mut(), 0);
            if !life(process)?.1 { return wrong("has ended"); }
            // SAFETY: both handles are open.
            done(unsafe { IsProcessInJob(process, self.job.as_raw_handle(), &mut inside) })?;
            if inside == 0 { return wrong("is not in its job"); }
            // SAFETY: the handle is open.
            done(unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) })?;
            let token = owned(token)?;
            if fact(&token, IS_CONTAINER)?[0] as u32 == 0 { return wrong("is in no container"); }
            let (own, sid) = (self.profile.as_ref().map_or(null_mut(), |profile| profile.sid), fact(&token, CONTAINER)?);
            // SAFETY: the room with the identity of the token is still there.
            if own.is_null() || sid[0] == 0 || unsafe { EqualSid(sid[0] as Handle, own) } == 0 { return wrong("is in another container"); }
            if fact(&token, TOKEN_CAPABILITIES)?[0] as u32 != 0 { return wrong("has capabilities"); }
            Ok(())
        }

        #[cfg(test)]
        pub(in super::super) fn id(&self) -> u32 {
            #[link(name = "kernel32")]
            unsafe extern "system" { fn GetProcessId(process: Handle) -> u32; }
            // SAFETY: the handle is open.
            unsafe { GetProcessId(self.process.as_raw_handle()) }
        }
        #[cfg(test)]
        pub(super) fn name(&self) -> Name { self.profile.as_ref().unwrap().name }
        #[cfg(test)]
        pub(super) fn job(&self) -> Handle { self.job.as_raw_handle() }
        #[cfg(test)]
        pub(super) fn handle(&self) -> Handle { self.process.as_raw_handle() }

        pub(in super::super) fn kill(&self) {
            // SAFETY: both handles are open. Ending what has ended does nothing.
            unsafe {
                TerminateJobObject(self.job.as_raw_handle(), 1);
                TerminateProcess(self.process.as_raw_handle(), 1);
            }
        }

        #[cfg(test)]
        pub(in super::super) fn has_ended(&self) -> bool { !life(self.process.as_raw_handle()).unwrap().1 }
    }

    /// Waits until a process that was ended is gone.
    fn wait(process: &OwnedHandle) {
        const MOST: u32 = 10_000;
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(process.as_raw_handle(), MOST); }
    }

    /// Containers whose processes still end.
    static LEAVING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

    /// The window does not wait until the memory of a page is free. A
    /// container can go only after its process.
    impl Drop for Contained {
        fn drop(&mut self) {
            self.kill();
            let Some(profile) = self.profile.take() else { return };
            let process = self.process.try_clone();
            let end = move || {
                if let Ok(process) = &process { wait(process); }
                drop(profile);
            };
            // The harness ends without waiting for other threads.
            if cfg!(test) { return end(); }
            *LEAVING.0.lock().unwrap_or_else(PoisonError::into_inner) += 1;
            let leaves = move || {
                end();
                *LEAVING.0.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
                LEAVING.1.notify_all();
            };
            if std::thread::Builder::new().name("page-container-end".into()).spawn(leaves).is_err() {
                *LEAVING.0.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
            }
        }
    }

    /// Waits until the containers of processes that were ended are gone. What
    /// takes longer is removed by the next window.
    pub(in super::super) fn settle() {
        let count = LEAVING.0.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = LEAVING.1.wait_timeout_while(count, std::time::Duration::from_secs(5), |count| *count > 0);
    }

    fn system_folder() -> io::Result<Vec<u16>> {
        let mut path = vec![0u16; 300];
        // SAFETY: the room has the size that is given.
        let length = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
        if length == 0 || length >= path.len() { return Err(io::Error::last_os_error()); }
        path.truncate(length + 1);
        Ok(path)
    }

    /// The variables of the new process. Windows puts the folder of the
    /// container in the place of this one, and starts none without it.
    fn variables(program: &Program) -> io::Result<Vec<u16>> {
        const FOLDER: &str = "LOCALAPPDATA";
        let folder = std::env::var_os(FOLDER).ok_or_else(|| io::Error::other("The folder of local data is not known."))?;
        let mut all: Vec<(String, std::ffi::OsString)> = program.variables.iter().map(|(name, value)| (name.clone(), value.into())).collect();
        all.push((FOLDER.into(), folder));
        all.sort();
        let mut block = Vec::new();
        for (name, value) in all {
            block.extend(name.encode_utf16());
            block.push(u16::from(b'='));
            block.extend(value.encode_wide());
            block.push(0);
        }
        block.push(0);
        Ok(block)
    }
}

/// Without Windows there is no window. Checks without one have a process with
/// the rights of its user.
#[cfg(not(windows))]
mod plain {
    use super::{Program, Started};
    use std::fs::File;
    use std::os::fd::OwnedFd;
    use std::process::{Child, Command, Stdio};
    use std::sync::{Mutex, PoisonError};

    pub(in super::super) struct Contained(Mutex<Child>);

    impl Contained {
        pub(in super::super) fn start(program: &Program) -> Result<Started, String> {
            let failed = |error: std::io::Error| format!("Cannot start the page process: {error}");
            let mut child = Command::new(&program.path).args(&program.arguments).env_clear()
                .envs(program.variables.iter().map(|(name, value)| (name, value)))
                .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(failed)?;
            let missing = || "Cannot start the page process: it has no pipe.".to_owned();
            let orders = File::from(OwnedFd::from(child.stdin.take().ok_or_else(missing)?));
            let results = File::from(OwnedFd::from(child.stdout.take().ok_or_else(missing)?));
            Ok(Started { process: Self(Mutex::new(child)), orders, results })
        }

        fn child(&self) -> std::sync::MutexGuard<'_, Child> { self.0.lock().unwrap_or_else(PoisonError::into_inner) }

        #[cfg(test)]
        pub(in super::super) fn id(&self) -> u32 { self.child().id() }

        pub(in super::super) fn kill(&self) { let _ = self.child().kill(); }

        #[cfg(test)]
        pub(in super::super) fn has_ended(&self) -> bool { self.child().try_wait().unwrap().is_some() }
    }

    impl Drop for Contained {
        fn drop(&mut self) { self.kill(); }
    }

    pub(in super::super) fn settle() {}
}
