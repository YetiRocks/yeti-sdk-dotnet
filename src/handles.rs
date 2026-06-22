//! Opaque handle types the ABI hands out as `*mut`, plus the connection
//! lifecycle exports.
//!
//! Each handle wraps a piece of shared-client state behind the pointer the C#
//! side holds. The streaming/stateful ones ([`CursorHandle`],
//! [`QueryHandle`], [`RecordStreamHandle`], [`SubscriptionHandle`]) hold their
//! inner value behind a [`tokio::sync::Mutex`] because a single managed handle
//! may be driven from any thread and the inner ops are `async`. Every handle is
//! boxed into the pointer and reclaimed by the matching `*_free` export.

use std::os::raw::{c_char, c_int};
use std::ptr;

use yeti_sdk::remote as client;

use crate::buffer::cstr;
use crate::error::{fail, set_error, ERR_CONNECTION, ERR_NULL_ARG, ERR_UTF8, OK};
use crate::runtime::runtime;

/// Opaque connection handle.
pub struct ClientHandle {
    pub(crate) client: client::Client,
}

/// Opaque scan-cursor handle.
pub struct CursorHandle {
    pub(crate) cursor: tokio::sync::Mutex<client::ScanCursor>,
}

/// Opaque FIQL-query handle. `sort_by`/`limit`/`offset` borrow `&self`, while
/// `close` consumes the `Query` by value — so the inner value is held in an
/// `Option` behind a `Mutex` (taken out on `close`), keeping the C# handle valid
/// across refine/terminal calls.
pub struct QueryHandle {
    pub(crate) query: tokio::sync::Mutex<Option<client::Query>>,
}

/// Opaque record-stream handle (the streaming variant of `Query::execute`).
pub struct RecordStreamHandle {
    pub(crate) stream: tokio::sync::Mutex<client::RecordStream>,
}

/// Opaque subscription handle (a table's update stream on the peer).
pub struct SubscriptionHandle {
    pub(crate) subscription: tokio::sync::Mutex<client::Subscription>,
}

/// Connect over TLS. `server_name` is the hostname verified against the peer's
/// leaf certificate; the dial is TLS-only (the SDK `connect` has no plaintext
/// path), trusting the public WebPKI root store so the peer must present a
/// certificate chaining to a public CA — mirroring `yeti-sdk-node`'s minimal
/// `connect(addr, serverName)` surface. On success writes the handle to `out`
/// and returns [`OK`]; otherwise returns an error status and leaves `out` null.
///
/// # Safety
/// `addr`/`server_name` must be null or NUL-terminated C strings; `out` must be
/// a writable `*mut *mut ClientHandle`.
#[no_mangle]
pub unsafe extern "C" fn yeti_connect(
    addr: *const c_char,
    server_name: *const c_char,
    out: *mut *mut ClientHandle,
) -> c_int {
    if out.is_null() {
        set_error("null out pointer");
        return ERR_NULL_ARG;
    }
    *out = ptr::null_mut();
    let Some(addr) = cstr(addr) else {
        set_error("addr is null or not UTF-8");
        return ERR_UTF8;
    };
    let Some(server_name) = cstr(server_name) else {
        set_error("server_name is null or not UTF-8");
        return ERR_UTF8;
    };
    let tls = client::TlsConfig::webpki(server_name);
    match runtime().block_on(client::connect(addr, tls)) {
        Ok(client) => {
            *out = Box::into_raw(Box::new(ClientHandle { client }));
            OK
        }
        Err(e) => fail(e),
    }
}

/// Connect over TLS, trusting exactly the CA cert(s) in `ca_pem` instead of the
/// public WebPKI root store — the dev / self-host path where the node presents a
/// certificate signed by a private CA (e.g. an mkcert root) that the public
/// roots reject. `server_name` is the hostname verified against the peer's leaf
/// certificate; the dial stays TLS-only (no plaintext, no skip-verify path). On
/// success writes the handle to `out` and returns [`OK`]; otherwise (a bad CA
/// PEM, or a connection error) returns an error status and leaves `out` null.
///
/// # Safety
/// `addr`/`server_name`/`ca_pem` must be null or NUL-terminated C strings;
/// `out` must be a writable `*mut *mut ClientHandle`.
#[no_mangle]
pub unsafe extern "C" fn yeti_connect_pinned(
    addr: *const c_char,
    server_name: *const c_char,
    ca_pem: *const c_char,
    out: *mut *mut ClientHandle,
) -> c_int {
    if out.is_null() {
        set_error("null out pointer");
        return ERR_NULL_ARG;
    }
    *out = ptr::null_mut();
    let Some(addr) = cstr(addr) else {
        set_error("addr is null or not UTF-8");
        return ERR_UTF8;
    };
    let Some(server_name) = cstr(server_name) else {
        set_error("server_name is null or not UTF-8");
        return ERR_UTF8;
    };
    let Some(ca_pem) = cstr(ca_pem) else {
        set_error("ca_pem is null or not UTF-8");
        return ERR_UTF8;
    };
    let tls = match client::TlsConfig::pinned_roots(ca_pem, server_name) {
        Ok(tls) => tls,
        Err(e) => {
            set_error(e.to_string());
            return ERR_CONNECTION;
        }
    };
    match runtime().block_on(client::connect(addr, tls)) {
        Ok(client) => {
            *out = Box::into_raw(Box::new(ClientHandle { client }));
            OK
        }
        Err(e) => fail(e),
    }
}

/// Free a client handle.
///
/// # Safety
/// `handle` must be a handle this library handed out, not yet freed, or null.
#[no_mangle]
pub unsafe extern "C" fn yeti_client_free(handle: *mut ClientHandle) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}
