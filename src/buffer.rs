//! The owned byte buffer ([`YetiBuf`]) collection results cross the ABI on, and
//! the C-string / byte-slice argument readers the exports share.
//!
//! A [`YetiBuf`] is allocated here (from a `Vec<u8>`) and released by the
//! caller through [`yeti_buf_free`]; the C# side copies the bytes out, then
//! frees. A null `ptr` with `len` `0` denotes an absent value (e.g. a `get`
//! miss).

use std::ffi::CStr;
use std::os::raw::c_char;
use std::ptr;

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
    /// Hand ownership of `v`'s allocation to the caller as a [`YetiBuf`]. An
    /// empty vec becomes the null/absent buffer (no allocation leaks).
    pub fn from_vec(mut v: Vec<u8>) -> Self {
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

    /// The null/absent buffer.
    pub fn null() -> Self {
        YetiBuf {
            ptr: ptr::null_mut(),
            len: 0,
        }
    }
}

/// Release a [`YetiBuf`] allocated by this library.
///
/// # Safety
/// `buf` must be a buffer this library handed out (via a `*_from_vec`), not yet
/// freed. Passing the null/absent buffer is a no-op.
#[no_mangle]
pub unsafe extern "C" fn yeti_buf_free(buf: YetiBuf) {
    if !buf.ptr.is_null() {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.len));
    }
}

/// Read a NUL-terminated C string as a `&str`, or `None` if it is null or not
/// valid UTF-8.
///
/// # Safety
/// `p` must be null or point at a NUL-terminated C string valid for the
/// returned lifetime.
pub unsafe fn cstr<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok()
}

/// View `len` bytes at `p` as a slice; the empty slice when `p` is null or
/// `len` is `0`.
///
/// # Safety
/// When `p` is non-null and `len` is non-zero, `p` must be valid for reads of
/// `len` bytes for the returned lifetime.
pub unsafe fn slice<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if p.is_null() || len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(p, len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_vec_yields_null_buffer() {
        let b = YetiBuf::from_vec(Vec::new());
        assert!(b.ptr.is_null());
        assert_eq!(b.len, 0);
    }

    #[test]
    fn non_empty_vec_roundtrips_through_a_buffer() {
        let b = YetiBuf::from_vec(vec![1, 2, 3, 4]);
        assert!(!b.ptr.is_null());
        assert_eq!(b.len, 4);
        // Reclaim it (and prove free of an owned buffer is sound).
        unsafe {
            let got = std::slice::from_raw_parts(b.ptr, b.len).to_vec();
            assert_eq!(got, vec![1, 2, 3, 4]);
            yeti_buf_free(b);
        }
    }

    #[test]
    fn free_of_null_buffer_is_a_noop() {
        unsafe { yeti_buf_free(YetiBuf::null()) };
    }

    #[test]
    fn slice_handles_null_and_zero_len() {
        unsafe {
            assert!(slice(ptr::null(), 0).is_empty());
            assert!(slice(ptr::null(), 5).is_empty());
            let data = [7u8, 8, 9];
            assert!(slice(ptr::null(), 0).is_empty());
            assert_eq!(slice(data.as_ptr(), 0), &[] as &[u8]);
            assert_eq!(slice(data.as_ptr(), 3), &[7, 8, 9]);
        }
    }

    #[test]
    fn cstr_reads_null_as_none() {
        unsafe { assert!(cstr(ptr::null()).is_none()) };
    }

    #[test]
    fn cstr_reads_a_valid_c_string() {
        let s = std::ffi::CString::new("hello").unwrap();
        unsafe { assert_eq!(cstr(s.as_ptr()), Some("hello")) };
    }
}
