//! The `telemetry/logs` export.
//!
//! `log.emit(severity, target, message, fields-frame)` ships one record into
//! the peer node's `tracing` subscriber, attributed to this caller. The fields
//! cross as the [`crate::frame`] fields frame; `severity` is the wire's integer
//! encoding mapped onto [`client::Severity`].

use std::os::raw::{c_char, c_int};

use yeti_sdk::remote as client;

use crate::buffer::cstr;
use crate::error::{fail, set_error, ERR_CODEC, ERR_NULL_ARG, ERR_UTF8, OK};
use crate::frame::parse_fields;
use crate::handles::ClientHandle;
use crate::require;
use crate::runtime::runtime;

/// Map the wire's integer severity onto [`client::Severity`]. Any out-of-range
/// value clamps to `Error`, matching the original adapter.
fn severity_of(raw: u8) -> client::Severity {
    match raw {
        0 => client::Severity::Trace,
        1 => client::Severity::Debug,
        2 => client::Severity::Info,
        3 => client::Severity::Warn,
        _ => client::Severity::Error,
    }
}

/// `log.emit(severity, target, message, fields-frame)`. The fields frame is
/// `u32 count`, then per field: `u32 klen`, key utf8, `u32 vlen`, value utf8.
///
/// # Safety
/// `h` live client handle; `target`/`message` C strings; `fields`/`fields_len`
/// a valid fields-frame byte range (or null/`0`).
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
    let sev = severity_of(severity);
    match runtime().block_on(log.emit(sev, target, message, fields)) {
        Ok(()) => OK,
        Err(e) => fail(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_maps_each_wire_value() {
        assert!(matches!(severity_of(0), client::Severity::Trace));
        assert!(matches!(severity_of(1), client::Severity::Debug));
        assert!(matches!(severity_of(2), client::Severity::Info));
        assert!(matches!(severity_of(3), client::Severity::Warn));
        assert!(matches!(severity_of(4), client::Severity::Error));
    }

    #[test]
    fn out_of_range_severity_clamps_to_error() {
        assert!(matches!(severity_of(5), client::Severity::Error));
        assert!(matches!(severity_of(255), client::Severity::Error));
    }
}
