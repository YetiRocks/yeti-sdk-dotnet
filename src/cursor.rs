//! The paged scan cursor exports (`open_scan`/`next`/`close`/`free`).
//!
//! `open_scan` hands back a [`CursorHandle`]; `next` pulls one bounded page (an
//! entries frame) at a time so a large scan never crosses the ABI as one
//! buffer; `close` releases the server-side resource early; `free` reclaims the
//! handle.

use std::os::raw::{c_char, c_int};
use std::ptr;

use crate::buffer::{cstr, YetiBuf};
use crate::error::{fail, set_error, ERR_NULL_ARG, ERR_UTF8, OK};
use crate::frame::frame_entries;
use crate::handles::{ClientHandle, CursorHandle};
use crate::require;
use crate::runtime::runtime;

/// `open_scan(table, prefix)` → cursor handle in `*out`.
///
/// # Safety
/// `h` live client handle; `table`/`prefix` C strings; `out` writable
/// `*mut *mut CursorHandle`.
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
///
/// # Safety
/// `c` live cursor handle; `out`/`done` writable out-params.
#[no_mangle]
pub unsafe extern "C" fn yeti_cursor_next(
    c: *mut CursorHandle,
    max: u32,
    out: *mut YetiBuf,
    done: *mut c_int,
) -> c_int {
    require!(
        !c.is_null() && !out.is_null() && !done.is_null(),
        ERR_NULL_ARG,
        "null arg"
    );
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
///
/// # Safety
/// `c` must be a live cursor handle.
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
///
/// # Safety
/// `c` must be a handle this library handed out, not yet freed, or null.
#[no_mangle]
pub unsafe extern "C" fn yeti_cursor_free(c: *mut CursorHandle) {
    if !c.is_null() {
        drop(Box::from_raw(c));
    }
}
