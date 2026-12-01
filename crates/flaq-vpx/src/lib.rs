//! VP8 and VP9 decoding, by libvpx's own decoders built from source
//! (libvpx/, BSD-licensed, with Google's royalty-free patent grant): what a
//! WebM video holds besides AV1. One frame's bytes in, its pictures out as
//! 8-bit 4:2:0 planes.

use std::ffi::{c_int, c_uchar, c_uint, c_void};
use std::ptr::NonNull;

unsafe extern "C" {
    fn flaq_vpx_open(vp9: c_int, threads: c_uint) -> *mut c_void;
    fn flaq_vpx_decode(d: *mut c_void, data: *const c_uchar, size: c_uint) -> c_int;
    fn flaq_vpx_next(d: *mut c_void, planes: *mut *const c_uchar, strides: *mut c_int, size: *mut c_uint) -> c_int;
    fn flaq_vpx_close(d: *mut c_void);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Vp8,
    Vp9,
}

/// A decoded picture, borrowed from the decoder until the next call.
pub struct Picture<'a> {
    pub width: usize,
    pub height: usize,
    /// Y, U and V.
    pub planes: [&'a [u8]; 3],
    pub strides: [usize; 3],
}

pub struct Decoder(NonNull<c_void>);

// SAFETY: a decoder is used from one thread at a time; libvpx keeps no
// thread-bound state in it.
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new(codec: Codec, threads: u32) -> Option<Self> {
        // SAFETY: the shim allocates the decoder, or returns null.
        NonNull::new(unsafe { flaq_vpx_open(c_int::from(codec == Codec::Vp9), threads) }).map(Self)
    }

    /// Decodes one frame's bytes; its pictures follow from `picture`.
    pub fn decode(&mut self, data: &[u8]) -> bool {
        let Ok(size) = c_uint::try_from(data.len()) else { return false };
        // SAFETY: the decoder is open and `data` is valid for `size` bytes.
        unsafe { flaq_vpx_decode(self.0.as_ptr(), data.as_ptr(), size) == 0 }
    }

    /// The next picture the last `decode` made.
    pub fn picture(&mut self) -> Option<Picture<'_>> {
        let (mut planes, mut strides, mut size) = ([std::ptr::null(); 3], [0 as c_int; 3], [0 as c_uint; 2]);
        // SAFETY: the decoder is open; the shim fills three planes, three
        // strides and two sizes, or returns 0.
        let got =
            unsafe { flaq_vpx_next(self.0.as_ptr(), planes.as_mut_ptr(), strides.as_mut_ptr(), size.as_mut_ptr()) };
        if got == 0 || strides.iter().any(|s| *s <= 0) {
            return None;
        }
        let (width, height) = (size[0] as usize, size[1] as usize);
        let strides = strides.map(|s| s as usize);
        let rows = [height, height.div_ceil(2), height.div_ceil(2)];
        // SAFETY: libvpx's image holds each plane for its stride times its
        // rows, and keeps it until the next decode, which needs `&mut self`.
        let planes = [0, 1, 2].map(|i| unsafe { std::slice::from_raw_parts(planes[i], strides[i] * rows[i]) });
        Some(Picture { width, height, planes, strides })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: opened by flaq_vpx_open, closed once.
        unsafe { flaq_vpx_close(self.0.as_ptr()) }
    }
}
