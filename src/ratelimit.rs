//! The `ingress/rate-limit` export and its `#[repr(C)]` decision struct.
//!
//! `check(bucket, key)` consumes one token from the peer's `(bucket, key)` slot
//! and writes a [`YetiRateDecision`] out-param the C# side maps to its
//! `RateDecision`.

use std::os::raw::{c_char, c_int};

use crate::buffer::cstr;
use crate::error::{fail, set_error, ERR_NULL_ARG, ERR_UTF8, OK};
use crate::handles::ClientHandle;
use crate::require;
use crate::runtime::runtime;

/// The outcome of a rate-limit `check`. `allowed` is whether a token was
/// available and consumed; `remaining` is the tokens left after this check;
/// `retry_after_ms` is the suggested wait before retrying when denied (`0` when
/// allowed).
#[repr(C)]
pub struct YetiRateDecision {
    /// Whether a token was available and consumed.
    pub allowed: bool,
    /// Tokens left after this check.
    pub remaining: u32,
    /// Suggested wait before retrying when denied (`0` when allowed).
    pub retry_after_ms: u32,
}

/// `check(bucket, key)` — consume one token from the peer's `(bucket, key)`
/// slot; writes the [`YetiRateDecision`] into `*out`.
///
/// # Safety
/// `h` live client handle; `bucket`/`key` C strings; `out` writable.
#[no_mangle]
pub unsafe extern "C" fn yeti_ratelimit_check(
    h: *mut ClientHandle,
    bucket: *const c_char,
    key: *const c_char,
    out: *mut YetiRateDecision,
) -> c_int {
    require!(!h.is_null() && !out.is_null(), ERR_NULL_ARG, "null arg");
    let rate_limit = (*h).client.rate_limit();
    let (Some(bucket), Some(key)) = (cstr(bucket), cstr(key)) else {
        set_error("bucket/key null or not UTF-8");
        return ERR_UTF8;
    };
    match runtime().block_on(rate_limit.check(bucket, key)) {
        Ok(decision) => {
            *out = YetiRateDecision {
                allowed: decision.allowed,
                remaining: decision.remaining,
                retry_after_ms: decision.retry_after_ms,
            };
            OK
        }
        Err(e) => fail(e),
    }
}
