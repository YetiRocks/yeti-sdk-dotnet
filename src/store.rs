//! The `persistence/store` exports: scalar ops (`put`/`get`/`delete`/`exists`/
//! `put_if_absent`/`count_prefix`) and collection ops (`scan`/`scan_prefix`/
//! `get_many`/`put_many`/`delete_many`).
//!
//! Collection arguments and results cross as the single length-framed buffer
//! the [`crate::frame`] codec produces; the scalar ops cross individual values
//! through out-params. Every call resolves the `Store` facade off the client
//! handle and blocks on the shared runtime.

use std::os::raw::{c_char, c_int};

use crate::buffer::{cstr, slice, YetiBuf};
use crate::error::{fail, set_error, ERR_CODEC, ERR_NULL_ARG, ERR_UTF8, OK};
use crate::frame::{frame_entries, frame_keys, frame_values, parse_entries, parse_keys};
use crate::handles::ClientHandle;
use crate::require;
use crate::runtime::runtime;

/// `put(table, key, value)`.
///
/// # Safety
/// `h` must be a live client handle; `table`/`key` NUL-terminated C strings;
/// `value`/`value_len` a valid byte range (or null/`0`).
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

/// `get(table, key)`. On a hit `*found` is set to `1` and `*out` carries the
/// bytes; on a miss `*found` is `0` and `*out` is empty.
///
/// # Safety
/// `h` must be a live client handle; `table`/`key` NUL-terminated C strings;
/// `out`/`found` writable out-params.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_get(
    h: *mut ClientHandle,
    table: *const c_char,
    key: *const c_char,
    out: *mut YetiBuf,
    found: *mut c_int,
) -> c_int {
    require!(
        !h.is_null() && !out.is_null() && !found.is_null(),
        ERR_NULL_ARG,
        "null arg"
    );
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
///
/// # Safety
/// `h` live client handle; `table`/`key` C strings; `result` writable.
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
///
/// # Safety
/// `h` live client handle; `table`/`key` C strings; `result` writable.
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
///
/// # Safety
/// `h` live client handle; `table`/`key` C strings; `value`/`value_len` a valid
/// byte range; `inserted` writable.
#[no_mangle]
pub unsafe extern "C" fn yeti_store_put_if_absent(
    h: *mut ClientHandle,
    table: *const c_char,
    key: *const c_char,
    value: *const u8,
    value_len: usize,
    inserted: *mut c_int,
) -> c_int {
    require!(
        !h.is_null() && !inserted.is_null(),
        ERR_NULL_ARG,
        "null arg"
    );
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
///
/// # Safety
/// `h` live client handle; `table`/`prefix` C strings; `count` writable.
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

/// `scan(table, prefix)` → keys frame in `*out`.
///
/// # Safety
/// `h` live client handle; `table`/`prefix` C strings; `out` writable.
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
///
/// # Safety
/// `h` live client handle; `table`/`prefix` C strings; `out` writable.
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
///
/// # Safety
/// `h` live client handle; `table` a C string; `keys`/`keys_len` a valid
/// keys-frame byte range; `out` writable.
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
///
/// # Safety
/// `h` live client handle; `table` a C string; `entries`/`entries_len` a valid
/// entries-frame byte range.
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
///
/// # Safety
/// `h` live client handle; `table` a C string; `keys`/`keys_len` a valid
/// keys-frame byte range; `removed` writable.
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
