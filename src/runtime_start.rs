//! The start of a script runtime. The browser makes the first objects itself,
//! always the same ones, before any script runs. The time limit is there to
//! stop scripts, so it begins after the start: a busy machine can delay the
//! start by any time. The limits for memory and work do hold.
use super::*;

/// Longer than any browser runs.
const NO_TIME_LIMIT: Duration = Duration::from_secs(100 * 365 * 24 * 60 * 60);

impl Runtime {
    /// Makes a runtime. `setup` adds what the page provides, as a part of the
    /// start. The error says which limit the start reached.
    pub(crate) fn start<T>(limits: limits::Limits, setup: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<(Self, T), String> {
        Self::start_families(limits, true, setup)
    }

    pub(super) fn start_families<T>(
        limits: limits::Limits, defer_families: bool, setup: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<(Self, T), String> {
        let mut runtime = Self::empty(limits, defer_families);
        runtime.job_deadline = Instant::now() + NO_TIME_LIMIT;
        // No script runs yet, and nothing that is made here is dropped.
        let value = runtime.hold_new_objects(|runtime| {
            runtime.initialize_realm_intrinsics().map_err(Fault::display)?;
            setup(runtime)
        })?;
        runtime.job_deadline = Instant::now() + Duration::from_secs(limits.job_seconds);
        Ok((runtime, value))
    }
}

/// Only tests take a start for granted.
#[cfg(test)]
impl Runtime {
    pub fn new() -> Self { Self::with_limits(limits::BROWSER) }

    pub(crate) fn for_test() -> Self { Self::with_limits(limits::REGRESSION) }

    pub(crate) fn for_capacity_test() -> Self { Self::with_limits(limits::CAPACITY_REGRESSION) }

    pub fn with_limits(limits: limits::Limits) -> Self {
        Self::start(limits, |_| Ok(())).unwrap_or_else(|error| panic!("{error}")).0
    }
}

#[cfg(test)]
impl Default for Runtime {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
#[path = "runtime_start_tests.rs"]
mod tests;
