//! AV1 pictures (video_webm.rs), by rav1d: the Rust port of dav1d,
//! BSD-licensed, with AV1 royalty-free under the Alliance for Open Media's
//! patent license. rav1d offers dav1d's C interface, so this keeps the
//! unsafe calls in one place: a context, data in, pictures out.

use std::ffi::c_int;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::include::dav1d::headers::DAV1D_PIXEL_LAYOUT_I420;
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_get_picture, dav1d_open,
    dav1d_picture_unref, dav1d_send_data,
};

use crate::video::Planes;

pub struct Decoder(Dav1dContext);

impl Decoder {
    pub fn new(threads: c_int) -> Option<Self> {
        let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
        // SAFETY: dav1d_default_settings writes every field.
        let mut settings = unsafe {
            dav1d_default_settings(NonNull::new(settings.as_mut_ptr())?);
            settings.assume_init()
        };
        settings.n_threads = threads;
        settings.max_frame_delay = 1;
        let mut context: Option<Dav1dContext> = None;
        // SAFETY: both pointers are to live values; dav1d_open reads the
        // settings and writes the context.
        let done = unsafe { dav1d_open(Some(NonNull::from(&mut context)), Some(NonNull::from(&mut settings))) };
        (done.0 == 0).then_some(context).flatten().map(Self)
    }

    /// Decodes one frame's bytes, shown at `at` seconds, giving `emit` each
    /// picture that is ready; false when `emit` said to stop.
    pub fn decode(&mut self, bytes: &[u8], at: f32, emit: &mut dyn FnMut(f32, &Planes<'_>) -> bool) -> bool {
        let mut data = Dav1dData::default();
        // SAFETY: dav1d_data_create allocates `bytes.len()` bytes in `data`
        // and returns them, or null; they are written before being sent.
        unsafe {
            let buf = dav1d_data_create(Some(NonNull::from(&mut data)), bytes.len());
            if buf.is_null() {
                return true;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
        }
        data.m.timestamp = (at * 1000.0) as i64;
        while data.sz > 0 {
            // SAFETY: the context is open, and `data` is dav1d's own.
            let sent = unsafe { dav1d_send_data(Some(self.0), Some(NonNull::from(&mut data))) };
            let (more, got) = self.drain(emit);
            if !more {
                // SAFETY: what is left of `data` goes back to dav1d.
                unsafe { dav1d_data_unref(Some(NonNull::from(&mut data))) };
                return false;
            }
            if sent.0 < 0 && got == 0 {
                // SAFETY: as above: data it would not take is let go.
                unsafe { dav1d_data_unref(Some(NonNull::from(&mut data))) };
                break;
            }
        }
        true
    }

    /// The pictures still held back, at the end.
    pub fn finish(&mut self, emit: &mut dyn FnMut(f32, &Planes<'_>) -> bool) {
        self.drain(emit);
    }

    /// Every picture ready: whether to go on, and how many there were.
    fn drain(&mut self, emit: &mut dyn FnMut(f32, &Planes<'_>) -> bool) -> (bool, usize) {
        let mut got = 0;
        loop {
            let mut picture = Dav1dPicture::default();
            // SAFETY: the context is open; `picture` is written on success.
            if unsafe { dav1d_get_picture(Some(self.0), Some(NonNull::from(&mut picture))) }.0 < 0 {
                return (true, got);
            }
            got += 1;
            let go_on = show(&picture, emit);
            // SAFETY: the picture came from dav1d_get_picture, let go once.
            unsafe { dav1d_picture_unref(Some(NonNull::from(&mut picture))) };
            if !go_on {
                return (false, got);
            }
        }
    }
}

/// A picture to `emit`, as 8-bit 4:2:0 (10-bit pictures shifted down);
/// other layouts are skipped.
fn show(p: &Dav1dPicture, emit: &mut dyn FnMut(f32, &Planes<'_>) -> bool) -> bool {
    let ([Some(y), Some(u), Some(v)], true) = (p.data, p.p.layout == DAV1D_PIXEL_LAYOUT_I420) else { return true };
    let (w, h) = (p.p.w.max(0) as usize, p.p.h.max(0) as usize);
    let (ys, cs) = (p.stride[0].max(0) as usize, p.stride[1].max(0) as usize);
    let at = p.m.timestamp as f32 / 1000.0;
    let rows = h.div_ceil(2);
    // SAFETY: dav1d holds each plane for its stride times its rows until
    // the picture is let go, after this returns.
    let (y, u, v) = unsafe {
        (
            std::slice::from_raw_parts(y.as_ptr() as *const u8, ys * h),
            std::slice::from_raw_parts(u.as_ptr() as *const u8, cs * rows),
            std::slice::from_raw_parts(v.as_ptr() as *const u8, cs * rows),
        )
    };
    if p.p.bpc == 8 {
        return emit(at, &Planes { width: w, height: h, y, u, v, strides: [ys, cs, cs] });
    }
    let down = |plane: &[u8]| -> Vec<u8> {
        plane.as_chunks::<2>().0.iter().map(|s| (u16::from_le_bytes(*s) >> (p.p.bpc - 8).clamp(0, 8)) as u8).collect()
    };
    let (y8, u8_, v8) = (down(y), down(u), down(v));
    emit(at, &Planes { width: w, height: h, y: &y8, u: &u8_, v: &v8, strides: [ys / 2, cs / 2, cs / 2] })
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let mut context = Some(self.0);
        // SAFETY: opened by dav1d_open, closed once.
        unsafe { dav1d_close(Some(NonNull::from(&mut context))) };
    }
}
