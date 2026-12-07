//! A stream's sound on Windows: WASAPI's process loopback (Windows 10 2004
//! and later), which records what a process tree plays, or everything but
//! it: the window's application when a window is shared, everything but
//! Flaq when a screen is.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{BLOB, COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
use windows::core::{Interface, implement};

use crate::stream_audio::{CHANNELS, Mix, RATE};

/// The process a shared window belongs to.
pub fn process_of_window(id: u64) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: a window handle from the capturer's list; a gone one gives 0.
    unsafe { GetWindowThreadProcessId(HWND(id as *mut _), Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(HANDLE);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(
        &self,
        _: windows::core::Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        // SAFETY: the event outlives the activation, which waits on it.
        unsafe { SetEvent(self.0) }
    }
}

pub fn record(only: Option<u32>, mix: Mix, stop: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        // SAFETY: COM for this thread, which owns everything made below.
        if let Err(err) = unsafe { run(only, &mix, &stop) } {
            eprintln!("flaq: the stream's sound: {err}");
        }
    });
}

/// Process loopback's client, for `only` or for everything but Flaq.
unsafe fn loopback(only: Option<u32>) -> windows::core::Result<IAudioClient> {
    let (pid, mode) = match only {
        Some(pid) => (pid, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
        None => (std::process::id(), PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE),
    };
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: mode,
            },
        },
    };
    let mut variant = PROPVARIANT::default();
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pBlobData: (&mut params as *mut AUDIOCLIENT_ACTIVATION_PARAMS).cast(),
        };
        let done = CreateEventW(None, false, false, None)?;
        let handler: IActivateAudioInterfaceCompletionHandler = Activated(done).into();
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&variant),
            &handler,
        )?;
        WaitForSingleObject(done, 5000);
        let (mut result, mut activated) = (windows::core::HRESULT(0), None);
        operation.GetActivateResult(&mut result, &mut activated)?;
        result.ok()?;
        activated.ok_or_else(windows::core::Error::empty)?.cast()
    }
}

unsafe fn run(only: Option<u32>, mix: &Mix, stop: &AtomicBool) -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let client = loopback(only)?;
        let format = WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * CHANNELS * 2,
            nBlockAlign: (CHANNELS * 2) as u16,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let flags =
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 200_000, 0, &format, None)?;
        let ready = CreateEventW(None, false, false, None)?;
        client.SetEventHandle(ready)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        while !stop.load(Ordering::Relaxed) {
            WaitForSingleObject(ready, 100);
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut status) = (std::ptr::null_mut(), 0u32, 0u32);
                capture.GetBuffer(&mut data, &mut frames, &mut status, None, None)?;
                let count = (frames * CHANNELS) as usize;
                let silent = status & 0x2 != 0; // AUDCLNT_BUFFERFLAGS_SILENT
                let samples = if silent || data.is_null() {
                    vec![0i16; count]
                } else {
                    std::slice::from_raw_parts(data.cast::<i16>(), count).to_vec()
                };
                capture.ReleaseBuffer(frames)?;
                mix.push(0, &samples);
            }
        }
        client.Stop()
    }
}
