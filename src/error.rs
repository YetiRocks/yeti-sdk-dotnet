//! Error status codes and the per-thread last-error channel.
//!
//! Every fallible export returns an [`i32`] status (`0` ok, else one of the
//! `ERR_*` codes here), and the human-readable message rides a thread-local the
//! caller reads with [`yeti_last_error`](crate::yeti_last_error). The codes
//! mirror the C# `YetiErrorKind` enum one-for-one.

use std::cell::RefCell;
use std::ffi::CString;
use std::os::raw::c_int;

use yeti_sdk::remote as client;

/// Success status returned by every fallible export.
pub const OK: c_int = 0;
/// The connection could not be established or was lost.
pub const ERR_CONNECTION: c_int = 1;
/// The remote replied with an error frame (or refused the op).
pub const ERR_REMOTE: c_int = 2;
/// A request/response payload could not be encoded or decoded.
pub const ERR_CODEC: c_int = 3;
/// A null/invalid argument was passed across the binding.
pub const ERR_NULL_ARG: c_int = 4;
/// A string argument was not valid UTF-8.
pub const ERR_UTF8: c_int = 5;

thread_local! {
    /// Last error message for the calling thread, fetched via
    /// [`yeti_last_error`](crate::yeti_last_error).
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

/// Record `msg` as this thread's last error, readable via
/// [`yeti_last_error`](crate::yeti_last_error).
pub fn set_error(msg: impl Into<Vec<u8>>) {
    let c = CString::new(msg).unwrap_or_else(|_| CString::new("error").unwrap());
    LAST_ERROR.with(|e| *e.borrow_mut() = Some(c));
}

/// Map a [`ClientError`](client::ClientError) onto its `ERR_*` status code.
pub fn status_of(e: &client::ClientError) -> c_int {
    match e {
        client::ClientError::Connection(_) => ERR_CONNECTION,
        client::ClientError::Remote(_) => ERR_REMOTE,
        client::ClientError::Codec(_) => ERR_CODEC,
    }
}

/// Record the client error in the thread-local and return its status code.
pub fn fail(e: client::ClientError) -> c_int {
    let code = status_of(&e);
    set_error(e.to_string());
    code
}

/// Run `f` with a reference to this thread's last-error `CString` (if any).
/// Used by [`yeti_last_error`](crate::yeti_last_error) to hand out the pointer.
pub fn with_last_error<R>(f: impl FnOnce(Option<&CString>) -> R) -> R {
    LAST_ERROR.with(|e| f(e.borrow().as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_codes_map_each_client_error_variant() {
        assert_eq!(
            status_of(&client::ClientError::Connection("x".into())),
            ERR_CONNECTION
        );
        assert_eq!(
            status_of(&client::ClientError::Remote("x".into())),
            ERR_REMOTE
        );
        assert_eq!(
            status_of(&client::ClientError::Codec("x".into())),
            ERR_CODEC
        );
    }

    #[test]
    fn fail_records_message_and_returns_code() {
        let code = fail(client::ClientError::Remote("boom".into()));
        assert_eq!(code, ERR_REMOTE);
        // The recorded message is the ClientError's Display text verbatim.
        let msg = with_last_error(|c| c.map(|c| c.to_string_lossy().into_owned()));
        assert_eq!(
            msg,
            Some(client::ClientError::Remote("boom".into()).to_string())
        );
    }

    #[test]
    fn set_error_rejecting_interior_nul_falls_back() {
        // A NUL byte can't live in a CString; set_error must not panic.
        set_error(vec![b'a', 0, b'b']);
        let msg = with_last_error(|c| c.map(|c| c.to_string_lossy().into_owned()));
        assert_eq!(msg.as_deref(), Some("error"));
    }
}
