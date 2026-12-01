//! The tray icon, as Discord's: Flaq's mark in the system tray (a red dot
//! on it while something waits for you), a click bringing the window back,
//! and a menu to open or quit. On Linux it is a StatusNotifierItem (ksni),
//! which KDE, Ubuntu's GNOME and most panels show (plain GNOME needs the
//! AppIndicator extension); on Windows a notification-area icon.

use std::sync::mpsc::{Receiver, Sender, channel};

const ICON: &[u8] = include_bytes!("../assets/img/icon-512.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    Quit,
}

/// Flaq's mark at `side` pixels as RGBA, with a red dot when `waiting`.
fn picture(side: u32, waiting: bool) -> image::RgbaImage {
    let mut img = image::load_from_memory(ICON)
        .map(|i| image::imageops::resize(&i.to_rgba8(), side, side, image::imageops::FilterType::Triangle))
        .unwrap_or_else(|_| image::RgbaImage::new(side, side));
    if waiting {
        let (r, c) = (side as f32 * 0.22, side as f32 * 0.76);
        for y in 0..side {
            for x in 0..side {
                let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
                if d <= r {
                    img.put_pixel(x, y, image::Rgba([0xD8, 0x3A, 0x3F, 255]));
                } else if d <= r + side as f32 * 0.05 {
                    img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
                }
            }
        }
    }
    img
}

/// The icon in the tray, and how to change it.
pub struct Tray {
    pub events: Receiver<TrayEvent>,
    waiting: bool,
    #[cfg(target_os = "linux")]
    handle: ksni::Handle<linux::FlaqTray>,
    #[cfg(target_os = "windows")]
    window: isize,
}

impl Tray {
    /// Shows the dot, or takes it away, when what waits changes.
    pub fn set_waiting(&mut self, waiting: bool) {
        if waiting == self.waiting {
            return;
        }
        self.waiting = waiting;
        #[cfg(target_os = "linux")]
        {
            let handle = self.handle.clone();
            crate::io::spawn(async move {
                handle.update(|t: &mut linux::FlaqTray| t.waiting = waiting).await;
            });
        }
        #[cfg(target_os = "windows")]
        windows::set_waiting(self.window, waiting);
    }
}

/// Starts the tray, or None where there is none to show it in.
pub async fn start() -> Option<Tray> {
    let (tx, events) = channel();
    #[cfg(target_os = "linux")]
    {
        let handle = linux::start(tx).await?;
        Some(Tray { events, waiting: false, handle })
    }
    #[cfg(target_os = "windows")]
    {
        let window = windows::start(tx)?;
        Some(Tray { events, waiting: false, window })
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = (tx, events);
        None
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use ksni::TrayMethods;

    use super::{Sender, TrayEvent, picture};

    pub struct FlaqTray {
        pub tx: Sender<TrayEvent>,
        pub waiting: bool,
    }

    impl ksni::Tray for FlaqTray {
        fn id(&self) -> String {
            "org.hyprlab.Flaq".into()
        }
        fn title(&self) -> String {
            "Flaq".into()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            [32u32, 64]
                .iter()
                .map(|side| {
                    let img = picture(*side, self.waiting);
                    // ARGB32 in network byte order.
                    let data = img.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
                    ksni::Icon { width: *side as i32, height: *side as i32, data }
                })
                .collect()
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.tx.send(TrayEvent::Open);
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::StandardItem;
            vec![
                StandardItem {
                    label: tr!("Open Flaq"),
                    activate: Box::new(|t: &mut Self| {
                        let _ = t.tx.send(TrayEvent::Open);
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: tr!("Quit Flaq"),
                    activate: Box::new(|t: &mut Self| {
                        let _ = t.tx.send(TrayEvent::Quit);
                    }),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    pub async fn start(tx: Sender<TrayEvent>) -> Option<ksni::Handle<FlaqTray>> {
        FlaqTray { tx, waiting: false }.disable_dbus_name(true).spawn().await.ok()
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::sync::{Mutex, OnceLock};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
        DispatchMessageW, GetCursorPos, GetMessageW, HICON, HWND_MESSAGE, LR_DEFAULTCOLOR, MF_STRING, MSG,
        PostMessageW, RegisterClassW, SetForegroundWindow, TPM_RETURNCMD, TrackPopupMenu, TranslateMessage, WM_APP,
        WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
    };

    use super::{Sender, TrayEvent, picture};

    const CALLBACK: u32 = WM_APP + 1;
    const REDRAW: u32 = WM_APP + 2;

    static EVENTS: OnceLock<Mutex<Sender<TrayEvent>>> = OnceLock::new();

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    fn icon(waiting: bool) -> HICON {
        let mut png = Vec::new();
        let img = picture(32, waiting);
        if img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_err() {
            return std::ptr::null_mut();
        }
        // SAFETY: the bytes are a PNG, which Windows takes as an icon resource.
        unsafe { CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR) }
    }

    fn data(window: HWND, waiting: bool) -> NOTIFYICONDATAW {
        // SAFETY: NOTIFYICONDATAW is plain data; zeroed is its empty state.
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = window;
        d.uID = 1;
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = CALLBACK;
        d.hIcon = icon(waiting);
        for (to, from) in d.szTip.iter_mut().zip(wide("Flaq")) {
            *to = from;
        }
        d
    }

    fn send(event: TrayEvent) {
        if let Some(tx) = EVENTS.get().and_then(|m| m.lock().ok()) {
            let _ = tx.send(event);
        }
    }

    unsafe extern "system" fn proc(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match (msg, lparam as u32) {
            (CALLBACK, WM_LBUTTONUP) => send(TrayEvent::Open),
            (CALLBACK, WM_RBUTTONUP) => unsafe {
                let menu = CreatePopupMenu();
                let (open, quit) = (wide(&tr!("Open Flaq")), wide(&tr!("Quit Flaq")));
                AppendMenuW(menu, MF_STRING, 1, open.as_ptr());
                AppendMenuW(menu, MF_STRING, 2, quit.as_ptr());
                let mut at = POINT { x: 0, y: 0 };
                GetCursorPos(&mut at);
                SetForegroundWindow(window);
                let chosen = TrackPopupMenu(menu, TPM_RETURNCMD, at.x, at.y, 0, window, std::ptr::null());
                DestroyMenu(menu);
                match chosen {
                    1 => send(TrayEvent::Open),
                    2 => send(TrayEvent::Quit),
                    _ => {}
                }
            },
            (REDRAW, _) => unsafe {
                let d = data(window, wparam != 0);
                Shell_NotifyIconW(NIM_MODIFY, &d);
            },
            _ => return unsafe { DefWindowProcW(window, msg, wparam, lparam) },
        }
        0
    }

    pub fn start(tx: Sender<TrayEvent>) -> Option<isize> {
        let _ = EVENTS.set(Mutex::new(tx));
        let (ready_tx, ready) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: a message-only window and its loop, on this thread alone.
            unsafe {
                let class = wide("FlaqTray");
                let mut wc: WNDCLASSW = std::mem::zeroed();
                wc.lpfnWndProc = Some(proc);
                wc.lpszClassName = class.as_ptr();
                RegisterClassW(&wc);
                let window = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                let d = data(window, false);
                if window.is_null() || Shell_NotifyIconW(NIM_ADD, &d) == 0 {
                    let _ = ready_tx.send(None);
                    return;
                }
                let _ = ready_tx.send(Some(window as isize));
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });
        ready.recv().ok().flatten()
    }

    pub fn set_waiting(window: isize, waiting: bool) {
        // SAFETY: the window lives as long as the app; posting is thread-safe.
        unsafe {
            PostMessageW(window as HWND, REDRAW, waiting as usize, 0);
        }
    }
}

impl crate::app::FlaqApp {
    /// The tray icon, then a look at it a few times a second: a click there
    /// brings the window back, Quit quits, and the dot follows what waits.
    pub fn start_tray(&mut self, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) {
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Some(tray) = crate::io::io(start()).await else { return };
            let _ = this.update(cx, |this, _| this.tray = Some(tray));
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
                let Ok(event) = this.update(cx, |this, cx| {
                    let waiting = this.accounts.iter().any(|a| a.entry(cx).mentions > 0);
                    let tray = this.tray.as_mut()?;
                    tray.set_waiting(waiting);
                    tray.events.try_recv().ok()
                }) else {
                    return;
                };
                match event {
                    Some(TrayEvent::Open) => {
                        let _ = handle.update(cx, |_, window, _| window.activate_window());
                    }
                    Some(TrayEvent::Quit) => {
                        cx.update(|cx| cx.quit());
                    }
                    None => {}
                }
            }
        })
        .detach();
    }
}
