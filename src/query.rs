//! The FIQL-query exports and its record stream.
//!
//! `open_query(table, fiql)` returns a [`QueryHandle`]; `sort_by`/`limit`/
//! `offset` refine it; `execute`/`count`/`each` materialize it; `close`
//! releases it early. The handle stays valid across refine + terminal calls
//! (the peer holds the query per-connection), like the scan cursor. `execute`
//! frames its rows as a records frame the C# side decodes (each record's value
//! is one row, with an empty key — the store entries shape). `each` returns a
//! [`RecordStreamHandle`] drained one row at a time.

use std::os::raw::{c_char, c_int};
use std::ptr;

use yeti_sdk::remote as client;

use crate::buffer::{cstr, YetiBuf};
use crate::error::{fail, set_error, ERR_NULL_ARG, ERR_UTF8, OK};
use crate::frame::frame_records;
use crate::handles::{ClientHandle, QueryHandle, RecordStreamHandle};
use crate::require;
use crate::runtime::runtime;

/// `open_query(table, fiql)` → query handle in `*out`.
///
/// # Safety
/// `h` live client handle; `table`/`fiql` C strings; `out` writable
/// `*mut *mut QueryHandle`.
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

/// Run `f` against the live `Query` for `q` (the handle persists across refine +
/// terminal calls). Returns `None` if the handle is null or already closed.
///
/// # Safety
/// `q` must be null or a live query handle.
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
///
/// # Safety
/// `q` a live query handle; `field` a NUL-terminated C string.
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
    match with_query(q, |query| {
        runtime().block_on(query.sort_by(field, ascending))
    }) {
        None => {
            set_error("null or closed query");
            ERR_NULL_ARG
        }
        Some(Ok(())) => OK,
        Some(Err(e)) => fail(e),
    }
}

/// `limit(n)` — cap the number of returned records.
///
/// # Safety
/// `q` must be a live query handle.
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
///
/// # Safety
/// `q` must be a live query handle.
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
///
/// # Safety
/// `q` a live query handle; `out` writable.
#[no_mangle]
pub unsafe extern "C" fn yeti_query_execute(q: *mut QueryHandle, out: *mut YetiBuf) -> c_int {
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
///
/// # Safety
/// `q` a live query handle; `count` writable.
#[no_mangle]
pub unsafe extern "C" fn yeti_query_count(q: *mut QueryHandle, count: *mut u32) -> c_int {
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
///
/// # Safety
/// `q` a live query handle; `out` writable `*mut *mut RecordStreamHandle`.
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
///
/// # Safety
/// `q` must be a live query handle.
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
///
/// # Safety
/// `q` must be a handle this library handed out, not yet freed, or null.
#[no_mangle]
pub unsafe extern "C" fn yeti_query_free(q: *mut QueryHandle) {
    if !q.is_null() {
        drop(Box::from_raw(q));
    }
}

/// Pull the next record (the row bytes) from a record stream. `*done` is `1`
/// once the stream ends (the buffer in `*out` is then empty and no further
/// records follow).
///
/// # Safety
/// `s` a live record-stream handle; `out`/`done` writable out-params.
#[no_mangle]
pub unsafe extern "C" fn yeti_record_stream_next(
    s: *mut RecordStreamHandle,
    out: *mut YetiBuf,
    done: *mut c_int,
) -> c_int {
    require!(
        !s.is_null() && !out.is_null() && !done.is_null(),
        ERR_NULL_ARG,
        "null arg"
    );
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
///
/// # Safety
/// `s` must be a handle this library handed out, not yet freed, or null.
#[no_mangle]
pub unsafe extern "C" fn yeti_record_stream_free(s: *mut RecordStreamHandle) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}
