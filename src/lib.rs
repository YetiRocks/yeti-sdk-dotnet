//! C ABI (P/Invoke) adapter for the Yeti SDK (ADR-025 generated-binding model).
//!
//! A **thin wrapper** over [`yeti_sdk::remote`] — it adds nothing but a C ABI
//! and the blocking-over-async bridge P/Invoke needs (P/Invoke is synchronous;
//! the shared client is async). The C# `Yeti.Sdk` package P/Invokes the exports
//! here, so the .NET surface delegates to the same client implementation the
//! uniffi bindings (Python/Swift/Kotlin) and the napi binding (Node/TS) wrap.
//! One source, no drift. Widening happens in `yeti-sdk` and this binding
//! follows on rebuild.
//!
//! # ABI shape
//!
//! - One process-wide multi-thread tokio runtime ([`runtime`]) backs every
//!   call; each FFI function blocks on it.
//! - Opaque handles (`*mut`) for `Client`, `ScanCursor`, `Query`, record
//!   streams, and subscriptions ([`handles`]); freed by the matching `*_free`
//!   export.
//! - Owned byte buffers cross as [`YetiBuf`](buffer::YetiBuf) (`ptr` + `len`),
//!   allocated here and released by
//!   [`yeti_buf_free`](buffer::yeti_buf_free); the C# side copies out then frees.
//! - Collections cross as a single length-framed buffer ([`frame`]) — the FFI's
//!   own framing, not the Yeti wire protocol (which lives in the Rust core).
//! - Fallible calls return an [`i32`] status (`0` ok, else a `ClientError`
//!   class); the message is fetched from a thread-local via [`yeti_last_error`].
//!
//! # Module map
//!
//! | Module | Holds |
//! |--------|-------|
//! | [`error`] | status codes + the per-thread last-error channel |
//! | [`runtime`] | the process-wide blocking-over-async tokio runtime |
//! | [`buffer`] | [`YetiBuf`](buffer::YetiBuf) + the C-string / byte-slice readers |
//! | [`handles`] | opaque handle types + the `connect` lifecycle exports |
//! | [`frame`] | the length-framed collection codec (pure, unit-tested) |
//! | [`store`] | `persistence/store` scalar + collection exports |
//! | [`cursor`] | the paged `open-scan` cursor exports |
//! | [`query`] | the FIQL filter-builder + record-stream exports |
//! | [`messaging`] | `messaging/publisher` + `messaging/subscriber` exports |
//! | [`ratelimit`] | the `ingress/rate-limit` export |
//! | [`log`] | the `telemetry/logs` export |

// The C ABI is the whole point of this crate; the client core stays
// `#![forbid(unsafe_code)]`.
#![allow(clippy::missing_safety_doc)]

use std::os::raw::c_char;
use std::ptr;

pub mod buffer;
pub mod cursor;
pub mod error;
pub mod frame;
pub mod handles;
pub mod log;
pub mod messaging;
pub mod query;
pub mod ratelimit;
pub mod runtime;
pub mod store;

/// Guard a fallible export: on a false condition, record `$msg` and return the
/// `$code` status. Shared by every op module.
#[macro_export]
macro_rules! require {
    ($cond:expr, $code:expr, $msg:expr) => {
        if !($cond) {
            $crate::error::set_error($msg);
            return $code;
        }
    };
}

/// Fetch the last error message for this thread as a NUL-terminated C string,
/// or null if none. The pointer is owned by the library and valid until the
/// next fallible call on this thread; copy it out promptly.
///
/// # Safety
/// The returned pointer must not outlive the next fallible call on this thread.
#[no_mangle]
pub unsafe extern "C" fn yeti_last_error() -> *const c_char {
    error::with_last_error(|c| c.map_or(ptr::null(), |c| c.as_ptr()))
}
