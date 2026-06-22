//! The process-wide tokio runtime backing the blocking-over-async bridge.
//!
//! P/Invoke is synchronous; the shared client is async. Every fallible export
//! blocks on this one multi-thread runtime to drive the underlying future to
//! completion before returning to the managed caller.

use std::sync::OnceLock;

use tokio::runtime::Runtime;

/// The process-wide runtime backing every blocking FFI call. Started lazily on
/// first use and shared for the lifetime of the process.
pub fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        Runtime::new().unwrap_or_else(|e| {
            // A runtime that cannot start is unrecoverable for the binding.
            panic!("yeti-sdk-dotnet: failed to start tokio runtime: {e}");
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_is_a_shared_singleton() {
        let a = runtime() as *const Runtime;
        let b = runtime() as *const Runtime;
        assert_eq!(a, b, "runtime() must return the same instance every call");
    }

    #[test]
    fn runtime_drives_a_future_to_completion() {
        let n = runtime().block_on(async { 20 + 22 });
        assert_eq!(n, 42);
    }
}
