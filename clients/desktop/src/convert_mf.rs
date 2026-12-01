//! A video's pictures read by Media Foundation, for converting
//! (convert.rs): Windows' own decoders, HEVC among them where its HEVC
//! extension is installed, giving NV12 frames at the video's size.

use std::path::Path;

use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFSample, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFCreateAttributes,
    MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video, MFSTARTUP_FULL, MFShutdown, MFStartup,
    MFVideoFormat_NV12,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::HSTRING;

use crate::convert::Take;
use crate::video::Planes;

fn unreadable(_: windows::core::Error) -> String {
    tr!("This computer can't read this video, so it is sent as it is.")
}

/// Every picture of the video at `path`, at its own size, until `take`
/// says stop. The size asked for is GStreamer's; Windows gives its own.
pub fn frames(path: &Path, _w: usize, _h: usize, take: &mut Take<'_>) -> Result<(), String> {
    // SAFETY: COM and Media Foundation are started for this thread and
    // shut down after; every interface is used while it is alive.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(unreadable)?;
        let read = read(path, take);
        let _ = MFShutdown();
        read
    }
}

/// # Safety
/// Media Foundation is started.
unsafe fn read(path: &Path, take: &mut Take<'_>) -> Result<(), String> {
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1).map_err(unreadable)?;
        let attrs = attrs.ok_or_else(|| unreadable(windows::core::Error::empty()))?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).map_err(unreadable)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs).map_err(unreadable)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).map_err(unreadable)?;
        reader.SetStreamSelection(stream, true).map_err(unreadable)?;
        let wanted = MFCreateMediaType().map_err(unreadable)?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(unreadable)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(unreadable)?;
        reader.SetCurrentMediaType(stream, None, &wanted).map_err(unreadable)?;
        let got = reader.GetCurrentMediaType(stream).map_err(unreadable)?;
        let size = got.GetUINT64(&MF_MT_FRAME_SIZE).map_err(unreadable)?;
        let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
        let stride = got.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(w, |s| (s as i32).unsigned_abs() as usize).max(w);
        let (mut u, mut v) = (vec![0u8; (w / 2) * h.div_ceil(2)], vec![0u8; (w / 2) * h.div_ceil(2)]);
        loop {
            let (mut flags, mut sample) = (0u32, None::<IMFSample>);
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)).map_err(unreadable)?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(());
            }
            let Some(sample) = sample else { continue };
            let buffer = sample.ConvertToContiguousBuffer().map_err(unreadable)?;
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut ptr, None, Some(&mut len)).map_err(unreadable)?;
            let data = std::slice::from_raw_parts(ptr, len as usize);
            // NV12: the Y rows (padded past h by some decoders), then U
            // and V interleaved at half size.
            let rows = (len as usize / stride * 2 / 3).max(h);
            let going = if data.len() >= stride * (rows + h / 2) {
                let pairs = &data[stride * rows..];
                for row in 0..h / 2 {
                    for col in 0..w / 2 {
                        u[row * (w / 2) + col] = pairs[row * stride + col * 2];
                        v[row * (w / 2) + col] = pairs[row * stride + col * 2 + 1];
                    }
                }
                take(&Planes {
                    width: w,
                    height: h,
                    y: &data[..stride * h],
                    u: &u,
                    v: &v,
                    strides: [stride, w / 2, w / 2],
                })
            } else {
                true
            };
            let _ = buffer.Unlock();
            if !going {
                return Ok(());
            }
        }
    }
}
