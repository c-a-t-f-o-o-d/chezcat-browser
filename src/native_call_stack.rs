//! Admission against the native thread's actual stack reservation.
//! https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getcurrentthreadstacklimits
use super::{Fault, Runtime};

// Parser, evaluator and call entry share the same native reservation, including
// a parser invoked by direct eval while script calls are still on the stack.
#[cfg(not(windows))]
pub(super) fn measured_stack(operation: &str) -> Option<Result<(), Fault>> {
    #[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64", target_pointer_width = "64"))]
    { linux::check(operation) }
    #[cfg(not(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64", target_pointer_width = "64")))]
    { let _ = operation; None }
}

impl Runtime {
    pub(super) fn check_native_evaluation_stack(&self) -> Result<(), Fault> {
        #[cfg(test)]
        if let Some(limit) = self.limits.test_native_evaluation_depth {
            if self.eval_depth >= limit {
                return Err(Fault::new(format!("Evaluation nesting limit reached ({limit}).")));
            }
        }

        #[cfg(windows)]
        {
            check_windows_stack("evaluator entry")
        }
        #[cfg(not(windows))]
        {
            if let Some(result) = measured_stack("evaluator entry") { return result; }
            if self.eval_depth >= super::MAX_EVAL_DEPTH {
                return Err(Fault::new(format!("Evaluation nesting limit reached on an unmeasured native stack ({}).", super::MAX_EVAL_DEPTH)));
            }
            Ok(())
        }
    }

    pub(super) fn check_native_call_stack(&self, operation: &'static str) -> Result<(), Fault> {
        #[cfg(test)]
        if let Some(limit) = self.limits.test_call_depth {
            if self.call_depth >= limit {
                return Err(Fault::new(format!("{operation} limit reached ({limit}).")));
            }
        }

        #[cfg(windows)]
        {
            check_windows_stack(operation)
        }
        #[cfg(not(windows))]
        {
            if let Some(result) = measured_stack(operation) { return result; }
            if self.call_depth >= super::MAX_CALL_DEPTH {
                return Err(Fault::new(format!("{operation} limit reached on an unmeasured native stack ({}).", super::MAX_CALL_DEPTH)));
            }
            Ok(())
        }
    }
}

#[cfg(windows)]
pub(super) fn check_windows_stack(operation: &'static str) -> Result<(), Fault> {
    let (available, headroom) = current_stack().ok_or_else(||
        Fault::new("Native Windows stack bounds are unavailable for this execution thread."))?;
    if available < headroom {
        return Err(Fault::new(format!(
            "Native stack headroom exhausted during {operation}: {available} bytes available; {headroom} bytes reserved for guarded evaluator work and unwind (native stack limit)."
        )));
    }
    Ok(())
}

#[cfg(windows)]
#[inline(never)]
fn current_stack() -> Option<(usize, usize)> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
    }
    let mut low = 0usize;
    let mut high = 0usize;
    // Both output pointers are live pointer-sized values on this thread.
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high); }
    let position = std::ptr::addr_of!(low) as usize;
    if !(low..high).contains(&position) { return None; }
    let stack = high - low;
    // The guarded evaluator and parser still contain native-stack work. Keep
    // up to the established one-MiB stress-test envelope available for that
    // work and unwinding, including when entered through a callback.
    let headroom = (1024 * 1024).min(stack / 3);
    Some((position - low, headroom))
}

// glibc's x86-64 LP64 pthread_attr_t is 56 bytes with long alignment.
// Query the actual calling thread once, including the initial process thread.
// Other ABIs and threads without trustworthy bounds keep the depth fallback.
// https://man7.org/linux/man-pages/man3/pthread_getattr_np.3.html
#[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64", target_pointer_width = "64"))]
mod linux {
    use super::Fault;
    use std::{ffi::c_void, mem::MaybeUninit};

    #[repr(C)]
    struct Attributes([u64; 7]);

    unsafe extern "C" {
        fn pthread_self() -> usize;
        fn pthread_getattr_np(thread: usize, attributes: *mut Attributes) -> i32;
        fn pthread_attr_getstack(attributes: *const Attributes, base: *mut *mut c_void, size: *mut usize) -> i32;
        fn pthread_attr_destroy(attributes: *mut Attributes) -> i32;
    }

    fn current_bounds() -> Option<(usize, usize)> {
        let mut attributes = MaybeUninit::<Attributes>::uninit();
        let mut base = std::ptr::null_mut();
        let mut size = 0usize;
        // SAFETY: The opaque output is sized/aligned for this ABI. Query only
        // after successful initialization, then destroy it even on query failure.
        unsafe {
            if pthread_getattr_np(pthread_self(), attributes.as_mut_ptr()) != 0 { return None; }
            let status = pthread_attr_getstack(attributes.as_ptr(), &mut base, &mut size);
            pthread_attr_destroy(attributes.as_mut_ptr());
            if status != 0 || base.is_null() || size == 0 { return None; }
        }
        let low = base as usize;
        Some((low, low.checked_add(size)?))
    }

    thread_local! {
        static BOUNDS: Option<(usize, usize)> = current_bounds();
    }

    #[inline(never)]
    pub(super) fn check(operation: &str) -> Option<Result<(), Fault>> {
        let (low, high) = BOUNDS.try_with(|bounds| *bounds).ok()??;
        let marker = 0u8;
        let position = std::ptr::addr_of!(marker) as usize;
        if !(low..high).contains(&position) { return None; }
        let available = position - low;
        let headroom = (1024 * 1024).min((high - low) / 3);
        Some(if available < headroom {
            Err(Fault::new(format!(
                "Native stack headroom exhausted during {operation}: {available} bytes available; {headroom} bytes reserved for guarded evaluator work and unwind (native stack limit)."
            )))
        } else { Ok(()) })
    }
}

#[cfg(all(test, any(windows, all(target_os = "linux", target_env = "gnu", target_arch = "x86_64", target_pointer_width = "64"))))]
mod tests {
    use super::*;
    use super::super::{Host, Value};

    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("No fixture host read.".into()) }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("No fixture host write.".into()) }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("No fixture host call.".into()) }
    }

    #[test]
    fn repeated_script_calls_100000_timing_fixture() {
        let mut runtime = Runtime::new();
        let start = std::time::Instant::now();
        let result = runtime.execute(
            "function add_one(value){return value+1;} var total=0; for(var i=0;i<100000;i++)total=add_one(total); total;",
            &mut NoHost,
        );
        eprintln!("SCRIPT_CALL_MICROS={}", start.elapsed().as_micros());
        assert_eq!(result.unwrap().to_number(), 100000.0);
        assert!(runtime.transient_registration_is_empty());
    }

    #[inline(never)]
    fn toward_floor(runtime: &Runtime, entered: usize) -> (usize, Fault) {
        #[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64", target_pointer_width = "64"))]
        assert!(linux::check("test bounds").is_some(), "thread stack bounds unavailable");
        let mut frame = [0u8; 16 * 1024];
        std::hint::black_box(&mut frame);
        let result = match runtime.check_native_call_stack("test caller") {
            Err(fault) => (entered, fault),
            Ok(()) => toward_floor(runtime, entered + 1),
        };
        std::hint::black_box(&frame);
        result
    }

    #[test]
    fn explicit_regression_depth_also_checks_the_real_stack_floor() {
        std::thread::Builder::new().stack_size(1024 * 1024).spawn(|| {
            let runtime = Runtime::for_test();
            // This fixture consumes stack without increasing script depth.
            let (entered, fault) = toward_floor(&runtime, 0);
            assert!(entered > 8);
            assert_eq!(runtime.call_depth, 0);
            assert!(fault.message.contains("Native stack headroom exhausted"), "{}", fault.message);
            assert!(runtime.check_native_call_stack("after unwind").is_ok());
        }).unwrap().join().unwrap();
    }

    #[test]
    fn browser_native_call_stack_stops_before_the_real_one_mib_stack_floor() {
        std::thread::Builder::new().stack_size(1024 * 1024).spawn(|| {
            let runtime = Runtime::new();
            let (entered, fault) = toward_floor(&runtime, 0);
            assert!(entered > 8, "entered {entered}");
            assert!(fault.message.contains("Native stack headroom exhausted"), "{}", fault.message);
            assert!(runtime.check_native_call_stack("after unwind").is_ok());
        }).unwrap().join().unwrap();
    }

    #[test]
    fn browser_native_call_stack_runs_finite_script_and_accessor_recursion_past_regression_depth() {
        std::thread::Builder::new().stack_size(8 * 1024 * 1024).spawn(|| {
            let mut runtime = Runtime::new();
            let result = runtime.execute(r#"
function descend(level){
    if(level===0)return Object.getPrototypeOf({})===Object.prototype?1:0;
    return descend(level-1)+1;
}
var cursor=0;
var entry={get depth(){
    if(++cursor===48)return 1;
    return entry.depth+1;
}};
descend(64)+entry.depth;
"#, &mut NoHost);
            assert_eq!(result.unwrap().to_number(), 113.0);
            assert_eq!(runtime.call_depth, 0);
            assert!(runtime.transient_registration_is_empty());
        }).unwrap().join().unwrap();
    }
}
