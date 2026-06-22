//! The `messaging/publisher` and `messaging/subscriber` exports.
//!
//! `publish` is a single fire-and-forget call (no handle). `subscribe` opens a
//! table's update stream as a [`SubscriptionHandle`] the caller drains with
//! `subscription_next` (each event's key/value cross as [`YetiBuf`]s the caller
//! frees) and reclaims with `subscription_free`.

use std::os::raw::{c_char, c_int};
use std::ptr;

use crate::buffer::{cstr, slice, YetiBuf};
use crate::error::{fail, set_error, ERR_NULL_ARG, ERR_UTF8, OK};
use crate::handles::{ClientHandle, SubscriptionHandle};
use crate::require;
use crate::runtime::runtime;

/// `publish(table, op, key, value)` — fire-and-forget. `op` is the `pubsub-op`
/// u8: `0` create, `1` update, `2` delete. No handle; a single call.
///
/// # Safety
/// `h` live client handle; `table`/`key` C strings; `value`/`value_len` a valid
/// byte range (or null/`0`).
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
///
/// # Safety
/// `h` live client handle; `table` a C string; `filter` null or a C string;
/// `out` writable `*mut *mut SubscriptionHandle`.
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
/// freed by the caller with [`yeti_buf_free`](crate::yeti_buf_free).
///
/// # Safety
/// `s` a live subscription handle; every out-param writable.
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
        !s.is_null()
            && !op.is_null()
            && !key.is_null()
            && !value.is_null()
            && !timestamp_ms.is_null()
            && !done.is_null(),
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
///
/// # Safety
/// `s` must be a handle this library handed out, not yet freed, or null.
#[no_mangle]
pub unsafe extern "C" fn yeti_subscription_free(s: *mut SubscriptionHandle) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}
