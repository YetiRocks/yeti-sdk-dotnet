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
//! - One process-wide multi-thread tokio runtime backs every call; each FFI
//!   function blocks on it.
//! - Opaque handles (`*mut`) for `Client` and `ScanCursor`; freed by the
//!   matching `*_free` export.
//! - Owned byte buffers cross as [`YetiBuf`] (`ptr` + `len`), allocated here and
//!   released by [`yeti_buf_free`]; the C# side copies out then frees.
//! - Fallible calls return an [`i32`] status (`0` ok, else a [`ClientError`]
//!   class); the message is fetched from a thread-local via [`yeti_last_error`].

// The C ABI is the whole point of this crate; the client core stays
// `#![forbid(unsafe_code)]`.
#![allow(clippy::missing_safety_doc)]

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};
use std::os::raw::c_int;
use std::ptr;
use std::sync::OnceLock;

use tokio::runtime::Runtime;
use yeti_sdk::remote as client;

/// Status codes returned by fallible exports. `0` is success.
const OK: c_int = 0;
const ERR_CONNECTION: c_int = 1;
const ERR_REMOTE: c_int = 2;
const ERR_CODEC: c_int = 3;
const ERR_NULL_ARG: c_int = 4;
const ERR_UTF8: c_int = 5;

thread_local! {
    /// Last error message for the calling thread, fetched via [`yeti_last_error`].
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

fn set_error(msg: impl Into<Vec<u8>>) {
    let c = CString::new(msg).unwrap_or_else(|_| CString::new("error").unwrap());
    LAST_ERROR.with(|e| *e.borrow_mut() = Some(c));
}

fn status_of(e: &client::ClientError) -> c_int {
    match e {
        client::ClientError::Connection(_) => ERR_CONNECTION,
        client::ClientError::Remote(_) => ERR_REMOTE,
        client::ClientError::Codec(_) => ERR_CODEC,
    }
}

/// Record the client error in the thread-local and return its status code.
fn fail(e: client::ClientError) -> c_int {
    let code = status_of(&e);
    set_error(e.to_string());
    code
}

/// The process-wide runtime backing every blocking FFI call.
fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        Runtime::new().unwrap_or_else(|e| {
            // A runtime that cannot start is unrecoverable for the binding.
            panic!("yeti-sdk-dotnet: failed to start tokio runtime: {e}");
        })
    })
}

/// An owned byte buffer handed to the caller. Release with [`yeti_buf_free`].
/// A `ptr` of null with `len` `0` denotes an absent value (e.g. `get` miss).
#[repr(C)]
pub struct YetiBuf {
    /// Pointer to the bytes, or null when the buffer is empty/absent.
    pub ptr: *mut u8,
    /// Byte length.
    pub len: usize,
}

impl YetiBuf {
    fn from_vec(mut v: Vec<u8>) -> Self {
        if v.is_empty() {
            return YetiBuf {
                ptr: ptr::null_mut(),
                len: 0,
            };
        }
        v.shrink_to_fit();
        let len = v.len();
        let ptr = v.as_mut_ptr();
        std::mem::forget(v);
        YetiBuf { ptr, len }
    }

    fn null() -> Self {
        YetiBuf {
            ptr: ptr::null_mut(),
            len: 0,
        }
    }
}

/// Release a [`YetiBuf`] allocated by this library.
#[no_mangle]
pub unsafe extern "C" fn yeti_buf_free(buf: YetiBuf) {
    if !buf.ptr.is_null() {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.len));
    }
}

/// Fetch the last error message for this thread as a NUL-terminated C string,
/// or null if none. The pointer is owned by the library and valid until the
/// next fallible call on this thread; copy it out promptly.
#[no_mangle]
pub unsafe extern "C" fn yeti_last_error() -> *const c_char {
    LAST_ERROR.with(|e| {
        e.borrow()
            .as_ref()
            .map_or(ptr::null(), |c| c.as_ptr())
    })
}

// --- handles --------------------------------------------------------------

/// Opaque connection handle.
pub struct ClientHandle {
    client: client::Client,
}

/// Opaque scan-cursor handle.
pub struct CursorHandle {
    cursor: tokio::sync::Mutex<client::ScanCursor>,
}

/// Opaque FIQL-query handle. `sort_by`/`limit`/`offset` borrow `&self`, while
/// `close` consumes the `Query` by value — so the inner value is held in an
/// `Option` behind a `Mutex` (taken out on `close`, like the cursor's
/// remove-poll-reinsert pattern but kept in one slot so the C# handle stays
/// valid across refine/terminal calls).
pub struct QueryHandle {
    query: tokio::sync::Mutex<Option<client::Query>>,
}

/// Opaque record-stream handle (the streaming variant of `Query::execute`).
pub struct RecordStreamHandle {
    stream: tokio::sync::Mutex<client::RecordStream>,
}

/// Opaque subscription handle (a table's update stream on the peer).
pub struct SubscriptionHandle {
    subscription: tokio::sync::Mutex<client::Subscription>,
}

unsafe fn cstr<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok()
}

/// Connect over TLS. `server_name` is the hostname verified against the peer's
/// leaf certificate; the dial is TLS-only (the SDK `connect` has no plaintext
/// path), trusting the public WebPKI root store so the peer must present a
/// certificate chaining to a public CA — mirroring `yeti-sdk-node`'s minimal
/// `connect(addr, serverName)` surface. On success writes the handle to `out`
/// and returns [`OK`]; otherwise returns an error status and leaves `out` null.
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
#[no_mangle]
pub unsafe extern "C" fn yeti_client_free(handle: *mut ClientHandle) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}

// --- store: scalar ops ----------------------------------------------------

macro_rules! require {
    ($cond:expr, $code:expr, $msg:expr) => {
        if !($cond) {
            set_error($msg);
            return $code;
        }
    };
}

/// `put(table, key, value)`.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_put(
    h: *mut ClientHandle,
    table: *const c_char,
    key: *const c_char,
    value: *const u8,
    value_len: usize,
) -> c_int {
    require!(!h.is_null(), ERR_NULL_ARG, "null client");
    let store = (*h).client.store();
    let (Some(table), Some(key)) = (cstr(table), cstr(key)) else {
        set_error("table/key null or not UTF-8");
        return ERR_UTF8;
    };
    let value = slice(value, value_len);
    match runtime().block_on(store.put(table, key, value)) {
        Ok(()) => OK,
        Err(e) => fail(e),
    }
}

unsafe fn slice<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(p, len)
    }
}

/// `get(table, key)`. On a hit `*found` is set to `1` and `*out` carries the
/// bytes; on a miss `*found` is `0` and `*out` is empty.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_get(
    h: *mut ClientHandle,
    table: *const c_char,
    key: *const c_char,
    out: *mut YetiBuf,
    found: *mut c_int,
) -> c_int {
    require!(!h.is_null() && !out.is_null() && !found.is_null(), ERR_NULL_ARG, "null arg");
    *out = YetiBuf::null();
    *found = 0;
    let store = (*h).client.store();
    let (Some(table), Some(key)) = (cstr(table), cstr(key)) else {
        set_error("table/key null or not UTF-8");
        return ERR_UTF8;
    };
    match runtime().block_on(store.get(table, key)) {
        Ok(Some(v)) => {
            *found = 1;
            *out = YetiBuf::from_vec(v);
            OK
        }
        Ok(None) => OK,
        Err(e) => fail(e),
    }
}

/// `delete(table, key)` → `*result` is `1` if the key existed.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_delete(
    h: *mut ClientHandle,
    table: *const c_char,
    key: *const c_char,
    result: *mut c_int,
) -> c_int {
    require!(!h.is_null() && !result.is_null(), ERR_NULL_ARG, "null arg");
    let store = (*h).client.store();
    let (Some(table), Some(key)) = (cstr(table), cstr(key)) else {
        set_error("table/key null or not UTF-8");
        return ERR_UTF8;
    };
    match runtime().block_on(store.delete(table, key)) {
        Ok(b) => {
            *result = c_int::from(b);
            OK
        }
        Err(e) => fail(e),
    }
}

/// `exists(table, key)` → `*result` is `1` if present.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_exists(
    h: *mut ClientHandle,
    table: *const c_char,
    key: *const c_char,
    result: *mut c_int,
) -> c_int {
    require!(!h.is_null() && !result.is_null(), ERR_NULL_ARG, "null arg");
    let store = (*h).client.store();
    let (Some(table), Some(key)) = (cstr(table), cstr(key)) else {
        set_error("table/key null or not UTF-8");
        return ERR_UTF8;
    };
    match runtime().block_on(store.exists(table, key)) {
        Ok(b) => {
            *result = c_int::from(b);
            OK
        }
        Err(e) => fail(e),
    }
}

/// `put_if_absent(table, key, value)` → `*inserted` is `1` if inserted.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_put_if_absent(
    h: *mut ClientHandle,
    table: *const c_char,
    key: *const c_char,
    value: *const u8,
    value_len: usize,
    inserted: *mut c_int,
) -> c_int {
    require!(!h.is_null() && !inserted.is_null(), ERR_NULL_ARG, "null arg");
    let store = (*h).client.store();
    let (Some(table), Some(key)) = (cstr(table), cstr(key)) else {
        set_error("table/key null or not UTF-8");
        return ERR_UTF8;
    };
    let value = slice(value, value_len);
    match runtime().block_on(store.put_if_absent(table, key, value)) {
        Ok(b) => {
            *inserted = c_int::from(b);
            OK
        }
        Err(e) => fail(e),
    }
}

/// `count_prefix(table, prefix)` → `*count`.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_count_prefix(
    h: *mut ClientHandle,
    table: *const c_char,
    prefix: *const c_char,
    count: *mut u32,
) -> c_int {
    require!(!h.is_null() && !count.is_null(), ERR_NULL_ARG, "null arg");
    let store = (*h).client.store();
    let (Some(table), Some(prefix)) = (cstr(table), cstr(prefix)) else {
        set_error("table/prefix null or not UTF-8");
        return ERR_UTF8;
    };
    match runtime().block_on(store.count_prefix(table, prefix)) {
        Ok(n) => {
            *count = n;
            OK
        }
        Err(e) => fail(e),
    }
}

// --- store: collection ops ------------------------------------------------
//
// Lists of entries / values cross the ABI as a single msgpack-free, length-
// framed buffer the C# side decodes. Framing (all integers little-endian):
//   entries: u32 count, then per entry: u32 key_len, key utf8, u32 val_len, val
//   values (get_many): u32 count, then per slot: u8 present, [u32 len, bytes]
//   keys (scan):       u32 count, then per key: u32 len, key utf8
// This keeps the C ABI to one owned buffer per call; no msgpack on the wire of
// the FFI itself (the real wire protocol lives in yeti-sdk).

fn frame_entries(entries: &[client::Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for e in entries {
        let k = e.key.as_bytes();
        out.extend_from_slice(&(k.len() as u32).to_le_bytes());
        out.extend_from_slice(k);
        out.extend_from_slice(&(e.value.len() as u32).to_le_bytes());
        out.extend_from_slice(&e.value);
    }
    out
}

fn frame_keys(keys: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(keys.len() as u32).to_le_bytes());
    for k in keys {
        let b = k.as_bytes();
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(b);
    }
    out
}

fn frame_values(values: &[Option<Vec<u8>>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(values.len() as u32).to_le_bytes());
    for v in values {
        match v {
            Some(bytes) => {
                out.push(1);
                out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                out.extend_from_slice(bytes);
            }
            None => out.push(0),
        }
    }
    out
}

/// Parse the C#-supplied keys frame (`u32 count`, then `u32 len`+utf8 per key).
unsafe fn parse_keys(p: *const u8, len: usize) -> Option<Vec<String>> {
    let buf = slice(p, len);
    let mut off = 0usize;
    let count = read_u32(buf, &mut off)? as usize;
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        let klen = read_u32(buf, &mut off)? as usize;
        let bytes = buf.get(off..off + klen)?;
        off += klen;
        keys.push(String::from_utf8(bytes.to_vec()).ok()?);
    }
    Some(keys)
}

/// Parse the C#-supplied entries frame (same layout as [`frame_entries`]).
unsafe fn parse_entries(p: *const u8, len: usize) -> Option<Vec<client::Entry>> {
    let buf = slice(p, len);
    let mut off = 0usize;
    let count = read_u32(buf, &mut off)? as usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let klen = read_u32(buf, &mut off)? as usize;
        let kbytes = buf.get(off..off + klen)?;
        off += klen;
        let key = String::from_utf8(kbytes.to_vec()).ok()?;
        let vlen = read_u32(buf, &mut off)? as usize;
        let vbytes = buf.get(off..off + vlen)?;
        off += vlen;
        entries.push(client::Entry {
            key,
            value: vbytes.to_vec(),
        });
    }
    Some(entries)
}

fn read_u32(buf: &[u8], off: &mut usize) -> Option<u32> {
    let bytes = buf.get(*off..*off + 4)?;
    *off += 4;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// `scan(table, prefix)` → keys frame in `*out`.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_scan(
    h: *mut ClientHandle,
    table: *const c_char,
    prefix: *const c_char,
    out: *mut YetiBuf,
) -> c_int {
    require!(!h.is_null() && !out.is_null(), ERR_NULL_ARG, "null arg");
    *out = YetiBuf::null();
    let store = (*h).client.store();
    let (Some(table), Some(prefix)) = (cstr(table), cstr(prefix)) else {
        set_error("table/prefix null or not UTF-8");
        return ERR_UTF8;
    };
    match runtime().block_on(store.scan(table, prefix)) {
        Ok(keys) => {
            *out = YetiBuf::from_vec(frame_keys(&keys));
            OK
        }
        Err(e) => fail(e),
    }
}

/// `scan_prefix(table, prefix)` → entries frame in `*out`.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_scan_prefix(
    h: *mut ClientHandle,
    table: *const c_char,
    prefix: *const c_char,
    out: *mut YetiBuf,
) -> c_int {
    require!(!h.is_null() && !out.is_null(), ERR_NULL_ARG, "null arg");
    *out = YetiBuf::null();
    let store = (*h).client.store();
    let (Some(table), Some(prefix)) = (cstr(table), cstr(prefix)) else {
        set_error("table/prefix null or not UTF-8");
        return ERR_UTF8;
    };
    match runtime().block_on(store.scan_prefix(table, prefix)) {
        Ok(entries) => {
            *out = YetiBuf::from_vec(frame_entries(&entries));
            OK
        }
        Err(e) => fail(e),
    }
}

/// `get_many(table, keys-frame)` → values frame in `*out`.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_get_many(
    h: *mut ClientHandle,
    table: *const c_char,
    keys: *const u8,
    keys_len: usize,
    out: *mut YetiBuf,
) -> c_int {
    require!(!h.is_null() && !out.is_null(), ERR_NULL_ARG, "null arg");
    *out = YetiBuf::null();
    let store = (*h).client.store();
    let Some(table) = cstr(table) else {
        set_error("table null or not UTF-8");
        return ERR_UTF8;
    };
    let Some(keys) = parse_keys(keys, keys_len) else {
        set_error("malformed keys frame");
        return ERR_CODEC;
    };
    match runtime().block_on(store.get_many(table, &keys)) {
        Ok(values) => {
            *out = YetiBuf::from_vec(frame_values(&values));
            OK
        }
        Err(e) => fail(e),
    }
}

/// `put_many(table, entries-frame)`.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_put_many(
    h: *mut ClientHandle,
    table: *const c_char,
    entries: *const u8,
    entries_len: usize,
) -> c_int {
    require!(!h.is_null(), ERR_NULL_ARG, "null client");
    let store = (*h).client.store();
    let Some(table) = cstr(table) else {
        set_error("table null or not UTF-8");
        return ERR_UTF8;
    };
    let Some(entries) = parse_entries(entries, entries_len) else {
        set_error("malformed entries frame");
        return ERR_CODEC;
    };
    match runtime().block_on(store.put_many(table, &entries)) {
        Ok(()) => OK,
        Err(e) => fail(e),
    }
}

/// `delete_many(table, keys-frame)` → `*removed` count.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_delete_many(
    h: *mut ClientHandle,
    table: *const c_char,
    keys: *const u8,
    keys_len: usize,
    removed: *mut u32,
) -> c_int {
    require!(!h.is_null() && !removed.is_null(), ERR_NULL_ARG, "null arg");
    let store = (*h).client.store();
    let Some(table) = cstr(table) else {
        set_error("table null or not UTF-8");
        return ERR_UTF8;
    };
    let Some(keys) = parse_keys(keys, keys_len) else {
        set_error("malformed keys frame");
        return ERR_CODEC;
    };
    match runtime().block_on(store.delete_many(table, &keys)) {
        Ok(n) => {
            *removed = n;
            OK
        }
        Err(e) => fail(e),
    }
}

// --- scan cursor ----------------------------------------------------------

/// `open_scan(table, prefix)` → cursor handle in `*out`.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_open_scan(
    h: *mut ClientHandle,
    table: *const c_char,
    prefix: *const c_char,
    out: *mut *mut CursorHandle,
) -> c_int {
    require!(!h.is_null() && !out.is_null(), ERR_NULL_ARG, "null arg");
    *out = ptr::null_mut();
    let store = (*h).client.store();
    let (Some(table), Some(prefix)) = (cstr(table), cstr(prefix)) else {
        set_error("table/prefix null or not UTF-8");
        return ERR_UTF8;
    };
    match runtime().block_on(store.open_scan(table, prefix)) {
        Ok(cursor) => {
            *out = Box::into_raw(Box::new(CursorHandle {
                cursor: tokio::sync::Mutex::new(cursor),
            }));
            OK
        }
        Err(e) => fail(e),
    }
}

/// Pull the next page (up to `max`). `*done` is `1` once exhausted (the page in
/// `*out` is then empty and no further pages follow).
#[no_mangle]
pub unsafe extern "C" fn yeti_cursor_next(
    c: *mut CursorHandle,
    max: u32,
    out: *mut YetiBuf,
    done: *mut c_int,
) -> c_int {
    require!(!c.is_null() && !out.is_null() && !done.is_null(), ERR_NULL_ARG, "null arg");
    *out = YetiBuf::null();
    *done = 0;
    let res = runtime().block_on(async { (*c).cursor.lock().await.next(max).await });
    match res {
        Ok(Some(page)) => {
            *out = YetiBuf::from_vec(frame_entries(&page));
            OK
        }
        Ok(None) => {
            *done = 1;
            OK
        }
        Err(e) => fail(e),
    }
}

/// Release the server-side scan resource early (idempotent).
#[no_mangle]
pub unsafe extern "C" fn yeti_cursor_close(c: *mut CursorHandle) -> c_int {
    require!(!c.is_null(), ERR_NULL_ARG, "null cursor");
    let res = runtime().block_on(async { (*c).cursor.lock().await.close().await });
    match res {
        Ok(()) => OK,
        Err(e) => fail(e),
    }
}

/// Free a cursor handle.
#[no_mangle]
pub unsafe extern "C" fn yeti_cursor_free(c: *mut CursorHandle) {
    if !c.is_null() {
        drop(Box::from_raw(c));
    }
}

// --- query: FIQL filter builder -------------------------------------------
//
// `open_query(table, fiql)` returns a handle; `sort_by`/`limit`/`offset` refine
// it; `execute`/`count`/`each` materialize it; `close` releases it early. The
// handle stays valid across refine + terminal calls (the peer holds the query
// per-connection), exactly like the scan cursor. `execute` frames its rows as a
// records frame the C# side decodes (each record's value is one row; keys are
// empty — same `frame_*` shape the store collection ops use).

/// Frame a list of keyless records (a `Query::execute` result) as the entries
/// frame, with an empty key per record so the C# `DecodeEntries` reader handles
/// it unchanged. Layout matches [`frame_entries`].
fn frame_records(records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(records.len() as u32).to_le_bytes());
    for rec in records {
        // empty key
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(rec.len() as u32).to_le_bytes());
        out.extend_from_slice(rec);
    }
    out
}

/// `open_query(table, fiql)` → query handle in `*out`.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_open_query(
    h: *mut ClientHandle,
    table: *const c_char,
    fiql: *const c_char,
    out: *mut *mut QueryHandle,
) -> c_int {
    require!(!h.is_null() && !out.is_null(), ERR_NULL_ARG, "null arg");
    *out = ptr::null_mut();
    let store = (*h).client.store();
    let (Some(table), Some(fiql)) = (cstr(table), cstr(fiql)) else {
        set_error("table/fiql null or not UTF-8");
        return ERR_UTF8;
    };
    match runtime().block_on(store.query(table, fiql)) {
        Ok(query) => {
            *out = Box::into_raw(Box::new(QueryHandle {
                query: tokio::sync::Mutex::new(Some(query)),
            }));
            OK
        }
        Err(e) => fail(e),
    }
}

/// Run `f` against the live `Query` for `q` (the handle persists across refine
/// + terminal calls). Returns `None` if the handle is null or already closed.
unsafe fn with_query<R>(
    q: *mut QueryHandle,
    f: impl FnOnce(&client::Query) -> client::Result<R>,
) -> Option<client::Result<R>> {
    if q.is_null() {
        return None;
    }
    runtime().block_on(async {
        let guard = (*q).query.lock().await;
        guard.as_ref().map(f)
    })
}

/// `sort_by(field, ascending)` — add a sort key (applied in call order).
#[no_mangle]
pub unsafe extern "C" fn yeti_query_sort_by(
    q: *mut QueryHandle,
    field: *const c_char,
    ascending: bool,
) -> c_int {
    let Some(field) = cstr(field) else {
        set_error("field null or not UTF-8");
        return ERR_UTF8;
    };
    match with_query(q, |query| runtime().block_on(query.sort_by(field, ascending))) {
        None => {
            set_error("null or closed query");
            ERR_NULL_ARG
        }
        Some(Ok(())) => OK,
        Some(Err(e)) => fail(e),
    }
}

/// `limit(n)` — cap the number of returned records.
#[no_mangle]
pub unsafe extern "C" fn yeti_query_limit(q: *mut QueryHandle, n: u32) -> c_int {
    match with_query(q, |query| runtime().block_on(query.limit(n))) {
        None => {
            set_error("null or closed query");
            ERR_NULL_ARG
        }
        Some(Ok(())) => OK,
        Some(Err(e)) => fail(e),
    }
}

/// `offset(n)` — skip the first `n` matched records.
#[no_mangle]
pub unsafe extern "C" fn yeti_query_offset(q: *mut QueryHandle, n: u32) -> c_int {
    match with_query(q, |query| runtime().block_on(query.offset(n))) {
        None => {
            set_error("null or closed query");
            ERR_NULL_ARG
        }
        Some(Ok(())) => OK,
        Some(Err(e)) => fail(e),
    }
}

/// `execute()` → records frame in `*out` (each record's value is one row, with
/// an empty key; decode with the same reader as store entries).
#[no_mangle]
pub unsafe extern "C" fn yeti_query_execute(
    q: *mut QueryHandle,
    out: *mut YetiBuf,
) -> c_int {
    require!(!out.is_null(), ERR_NULL_ARG, "null out");
    *out = YetiBuf::null();
    match with_query(q, |query| runtime().block_on(query.execute())) {
        None => {
            set_error("null or closed query");
            ERR_NULL_ARG
        }
        Some(Ok(rows)) => {
            *out = YetiBuf::from_vec(frame_records(&rows));
            OK
        }
        Some(Err(e)) => fail(e),
    }
}

/// `count()` → `*count`.
#[no_mangle]
pub unsafe extern "C" fn yeti_query_count(
    q: *mut QueryHandle,
    count: *mut u32,
) -> c_int {
    require!(!count.is_null(), ERR_NULL_ARG, "null count");
    match with_query(q, |query| runtime().block_on(query.count())) {
        None => {
            set_error("null or closed query");
            ERR_NULL_ARG
        }
        Some(Ok(n)) => {
            *count = n;
            OK
        }
        Some(Err(e)) => fail(e),
    }
}

/// `each()` → record-stream handle in `*out` (the streaming variant of
/// `execute`). Drain with [`yeti_record_stream_next`]; free with
/// [`yeti_record_stream_free`].
#[no_mangle]
pub unsafe extern "C" fn yeti_query_each(
    q: *mut QueryHandle,
    out: *mut *mut RecordStreamHandle,
) -> c_int {
    require!(!out.is_null(), ERR_NULL_ARG, "null out");
    *out = ptr::null_mut();
    match with_query(q, |query| runtime().block_on(query.each())) {
        None => {
            set_error("null or closed query");
            ERR_NULL_ARG
        }
        Some(Ok(stream)) => {
            *out = Box::into_raw(Box::new(RecordStreamHandle {
                stream: tokio::sync::Mutex::new(stream),
            }));
            OK
        }
        Some(Err(e)) => fail(e),
    }
}

/// Release the peer-side query resource early (idempotent). `Query::close`
/// consumes the value, so take it out of the slot and drive `close` on it; the
/// handle is then empty (a later op returns the null-or-closed status).
#[no_mangle]
pub unsafe extern "C" fn yeti_query_close(q: *mut QueryHandle) -> c_int {
    require!(!q.is_null(), ERR_NULL_ARG, "null query");
    let res = runtime().block_on(async {
        let taken = (*q).query.lock().await.take();
        match taken {
            Some(query) => Some(query.close().await),
            None => None,
        }
    });
    match res {
        // Already closed — idempotent.
        None => OK,
        Some(Ok(())) => OK,
        Some(Err(e)) => fail(e),
    }
}

/// Free a query handle.
#[no_mangle]
pub unsafe extern "C" fn yeti_query_free(q: *mut QueryHandle) {
    if !q.is_null() {
        drop(Box::from_raw(q));
    }
}

/// Pull the next record (the row bytes) from a record stream. `*done` is `1`
/// once the stream ends (the buffer in `*out` is then empty and no further
/// records follow).
#[no_mangle]
pub unsafe extern "C" fn yeti_record_stream_next(
    s: *mut RecordStreamHandle,
    out: *mut YetiBuf,
    done: *mut c_int,
) -> c_int {
    require!(!s.is_null() && !out.is_null() && !done.is_null(), ERR_NULL_ARG, "null arg");
    *out = YetiBuf::null();
    *done = 0;
    let res = runtime().block_on(async { (*s).stream.lock().await.next().await });
    match res {
        Ok(Some(rec)) => {
            *out = YetiBuf::from_vec(rec);
            OK
        }
        Ok(None) => {
            *done = 1;
            OK
        }
        Err(e) => fail(e),
    }
}

/// Free a record-stream handle. The stream has no peer-side teardown of its
/// own; dropping it releases the local receiver.
#[no_mangle]
pub unsafe extern "C" fn yeti_record_stream_free(s: *mut RecordStreamHandle) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}

// --- messaging: publish / subscribe ---------------------------------------

/// `publish(table, op, key, value)` — fire-and-forget. `op` is the `pubsub-op`
/// u8: `0` create, `1` update, `2` delete. No handle; a single call.
#[no_mangle]
pub unsafe extern "C" fn yeti_publish(
    h: *mut ClientHandle,
    table: *const c_char,
    op: u8,
    key: *const c_char,
    value: *const u8,
    value_len: usize,
) -> c_int {
    require!(!h.is_null(), ERR_NULL_ARG, "null client");
    let publisher = (*h).client.publisher();
    let (Some(table), Some(key)) = (cstr(table), cstr(key)) else {
        set_error("table/key null or not UTF-8");
        return ERR_UTF8;
    };
    let value = slice(value, value_len);
    match runtime().block_on(publisher.publish(table, op, key, value)) {
        Ok(()) => OK,
        Err(e) => fail(e),
    }
}

/// `subscribe(table, filter)` → subscription handle in `*out`. `filter` is an
/// optional server-side FIQL expression — pass null to subscribe to every
/// change. Drain with [`yeti_subscription_next`]; free with
/// [`yeti_subscription_free`].
#[no_mangle]
pub unsafe extern "C" fn yeti_subscribe(
    h: *mut ClientHandle,
    table: *const c_char,
    filter: *const c_char,
    out: *mut *mut SubscriptionHandle,
) -> c_int {
    require!(!h.is_null() && !out.is_null(), ERR_NULL_ARG, "null arg");
    *out = ptr::null_mut();
    let subscriber = (*h).client.subscriber();
    let Some(table) = cstr(table) else {
        set_error("table null or not UTF-8");
        return ERR_UTF8;
    };
    // A null `filter` is `None` (subscribe to all); a non-null one is the FIQL.
    let filter = if filter.is_null() {
        None
    } else {
        match cstr(filter) {
            Some(f) => Some(f),
            None => {
                set_error("filter not UTF-8");
                return ERR_UTF8;
            }
        }
    };
    match runtime().block_on(subscriber.subscribe(table, filter)) {
        Ok(subscription) => {
            *out = Box::into_raw(Box::new(SubscriptionHandle {
                subscription: tokio::sync::Mutex::new(subscription),
            }));
            OK
        }
        Err(e) => fail(e),
    }
}

/// Pull the next event from a subscription. On success writes the event fields
/// into the out-params; `*done` is `1` once the peer closes the stream (the
/// other out-params are then left at their zeroed defaults).
///
/// `*op` is the `pubsub-op` u8; `*key` carries the key bytes (utf8) framed as a
/// [`YetiBuf`]; `*value` carries the value bytes as a [`YetiBuf`];
/// `*timestamp_ms` is the event time in epoch milliseconds. Both buffers are
/// freed by the caller with [`yeti_buf_free`].
#[no_mangle]
pub unsafe extern "C" fn yeti_subscription_next(
    s: *mut SubscriptionHandle,
    op: *mut u8,
    key: *mut YetiBuf,
    value: *mut YetiBuf,
    timestamp_ms: *mut u64,
    done: *mut c_int,
) -> c_int {
    require!(
        !s.is_null() && !op.is_null() && !key.is_null() && !value.is_null()
            && !timestamp_ms.is_null() && !done.is_null(),
        ERR_NULL_ARG,
        "null arg"
    );
    *op = 0;
    *key = YetiBuf::null();
    *value = YetiBuf::null();
    *timestamp_ms = 0;
    *done = 0;
    let res = runtime().block_on(async { (*s).subscription.lock().await.next().await });
    match res {
        Ok(Some(event)) => {
            *op = event.op;
            *key = YetiBuf::from_vec(event.key.into_bytes());
            *value = YetiBuf::from_vec(event.value);
            *timestamp_ms = event.timestamp_ms;
            OK
        }
        Ok(None) => {
            *done = 1;
            OK
        }
        Err(e) => fail(e),
    }
}

/// Free a subscription handle. Dropping it releases the local receiver; the
/// peer reaps its side when the connection closes.
#[no_mangle]
pub unsafe extern "C" fn yeti_subscription_free(s: *mut SubscriptionHandle) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}

// --- ingress: rate-limit --------------------------------------------------

/// The outcome of a rate-limit `check`, mirroring
/// [`RateDecision`](client::wire::ratelimit_codec::RateDecision). `allowed` is
/// whether a token was available and consumed; `remaining` is the tokens left
/// after this check; `retry_after_ms` is the suggested wait before retrying
/// when denied (`0` when allowed).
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

// --- telemetry/logs -------------------------------------------------------

/// `log.emit(severity, target, message, fields-frame)`. The fields frame is
/// `u32 count`, then per field: `u32 klen`, key utf8, `u32 vlen`, value utf8.
#[no_mangle]
pub unsafe extern "C" fn yeti_log_emit(
    h: *mut ClientHandle,
    severity: u8,
    target: *const c_char,
    message: *const c_char,
    fields: *const u8,
    fields_len: usize,
) -> c_int {
    require!(!h.is_null(), ERR_NULL_ARG, "null client");
    let log = (*h).client.log();
    let (Some(target), Some(message)) = (cstr(target), cstr(message)) else {
        set_error("target/message null or not UTF-8");
        return ERR_UTF8;
    };
    let Some(fields) = parse_fields(fields, fields_len) else {
        set_error("malformed fields frame");
        return ERR_CODEC;
    };
    let sev = match severity {
        0 => client::Severity::Trace,
        1 => client::Severity::Debug,
        2 => client::Severity::Info,
        3 => client::Severity::Warn,
        _ => client::Severity::Error,
    };
    match runtime().block_on(log.emit(sev, target, message, fields)) {
        Ok(()) => OK,
        Err(e) => fail(e),
    }
}

/// Parse the C#-supplied fields frame into `(key, value)` pairs.
unsafe fn parse_fields(p: *const u8, len: usize) -> Option<Vec<(String, String)>> {
    let buf = slice(p, len);
    let mut off = 0usize;
    let count = read_u32(buf, &mut off)? as usize;
    let mut fields = Vec::with_capacity(count);
    for _ in 0..count {
        let klen = read_u32(buf, &mut off)? as usize;
        let kbytes = buf.get(off..off + klen)?;
        off += klen;
        let vlen = read_u32(buf, &mut off)? as usize;
        let vbytes = buf.get(off..off + vlen)?;
        off += vlen;
        fields.push((
            String::from_utf8(kbytes.to_vec()).ok()?,
            String::from_utf8(vbytes.to_vec()).ok()?,
        ));
    }
    Some(fields)
}
