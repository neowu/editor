//! Raw Objective-C pointer aliases for the `msg_send!` call sites; prefer the typed `objc2-*`
//! APIs for new code.

#![allow(non_camel_case_types, non_upper_case_globals)]

use std::ffi::CStr;
use std::ffi::c_char;
use std::ffi::c_void;
use std::ops::Range;
use std::ptr;

use objc2::Encode;
use objc2::Encoding;
use objc2::RefEncode;
use objc2::class;
use objc2::msg_send;
use objc2::runtime::AnyObject;
pub(crate) use objc2_foundation::NSInteger;
pub(crate) use objc2_foundation::NSPoint;
pub(crate) use objc2_foundation::NSRect;
pub(crate) use objc2_foundation::NSSize;
pub(crate) use objc2_foundation::NSUInteger;

pub(crate) type id = *mut AnyObject;
pub(crate) const nil: id = ptr::null_mut();

pub(crate) const NSNotFound: NSInteger = NSInteger::MAX;

/// Creates a new `NSAutoreleasePool`; release it with `drain`.
pub(crate) unsafe fn autorelease_pool() -> id {
    unsafe { msg_send![class!(NSAutoreleasePool), new] }
}

/// Drains a pool created by [`autorelease_pool`].
pub(crate) unsafe fn drain(pool: id) {
    unsafe {
        let _: () = msg_send![pool, drain];
    }
}

/// Returns an `NSArray`'s element count.
pub(crate) unsafe fn array_count(array: id) -> NSUInteger {
    unsafe { msg_send![array, count] }
}

/// Returns an `NSArray`'s element at `index`.
unsafe fn array_object_at(array: id, index: NSUInteger) -> id {
    unsafe { msg_send![array, objectAtIndex: index] }
}

/// Iterates the elements of an `NSArray` (or other indexed collection).
pub(crate) unsafe fn array_iter(array: id) -> impl Iterator<Item = id> {
    let count = if array.is_null() { 0 } else { unsafe { array_count(array) } };
    (0..count).map(move |index| unsafe { array_object_at(array, index) })
}

pub(crate) trait NSStringExt {
    unsafe fn to_str(&self) -> &str;
}

impl NSStringExt for id {
    unsafe fn to_str(&self) -> &str {
        if self.is_null() {
            return "";
        }
        unsafe {
            let cstr: *const c_char = msg_send![*self, UTF8String];
            if cstr.is_null() { "" } else { CStr::from_ptr(cstr).to_str().expect("NSString is valid utf-8") }
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub(crate) struct NSRange {
    pub(crate) location: NSUInteger,
    pub(crate) length: NSUInteger,
}

impl NSRange {
    pub(crate) const fn invalid() -> Self {
        Self { location: NSNotFound as NSUInteger, length: 0 }
    }

    const fn is_valid(&self) -> bool {
        self.location != NSNotFound as NSUInteger
    }

    pub(crate) const fn to_range(self) -> Option<Range<usize>> {
        if self.is_valid() {
            let start = self.location;
            let end = start + self.length;
            Some(start..end)
        } else {
            None
        }
    }
}

impl From<Range<usize>> for NSRange {
    fn from(range: Range<usize>) -> Self {
        NSRange { location: range.start as NSUInteger, length: range.len() as NSUInteger }
    }
}

// SAFETY: `NSRange` is `#[repr(C)]` with the same layout as Foundation's `_NSRange`.
unsafe impl Encode for NSRange {
    const ENCODING: Encoding = objc2_foundation::NSRange::ENCODING;
}

// SAFETY: see the `Encode` impl above.
unsafe impl RefEncode for NSRange {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

/// Returns an autoreleased `NSString`.
pub(crate) unsafe fn ns_string(string: &str) -> id {
    const NS_UTF8_STRING_ENCODING: NSUInteger = 4;
    unsafe {
        let ns_string: id = msg_send![class!(NSString), alloc];
        let ns_string: id = msg_send![
            ns_string,
            initWithBytes: string.as_ptr().cast::<c_void>(),
            length: string.len(),
            encoding: NS_UTF8_STRING_ENCODING
        ];
        msg_send![ns_string, autorelease]
    }
}
