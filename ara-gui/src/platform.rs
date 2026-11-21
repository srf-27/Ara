pub(crate) const ICON_RGBA: &[u8] = include_bytes!("../assets/icon32.rgba");

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
pub(crate) fn is_admin() -> bool {
    #[link(name = "shell32")]
    extern "system" {
        fn IsUserAnAdmin() -> i32;
    }
    unsafe { IsUserAnAdmin() != 0 }
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn is_admin() -> bool {
    true
}

#[cfg(windows)]
pub(crate) fn restart_as_admin() -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    let path: Vec<u16> = std::env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            wide("runas").as_ptr(),
            path.as_ptr(),
            wide("--elevated-restart").as_ptr(),
            std::ptr::null(),
            1,
        )
    };
    if result as isize <= 32 {
        return Err(std::io::Error::other(format!(
            "Windows 错误 {}",
            result as isize
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn restart_as_admin() -> std::io::Result<()> {
    Ok(())
}

#[cfg(windows)]
const TRAY_GUID: u128 = 0xac561f3c_f92b_4d72_a912_5762ffbc74c9;

#[cfg(windows)]
static RESTORED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn tray_restored() -> bool {
    #[cfg(windows)]
    return RESTORED.swap(false, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(windows))]
    false
}

#[cfg(windows)]
fn restore_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    let hwnd = unsafe { FindWindowW(std::ptr::null(), wide("Ara").as_ptr()) };
    if !hwnd.is_null() {
        RESTORED.store(true, std::sync::atomic::Ordering::Relaxed);
        unsafe {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn tray_subclass(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    id: usize,
    _: usize,
) -> isize {
    use windows_sys::Win32::UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, NIN_BALLOONUSERCLICK},
        WindowsAndMessaging::WM_NCDESTROY,
    };

    // shortcut: tray-icon 0.26 uses 6002 for Shell callbacks, revisit when updating the crate.
    if message == 6002 && lparam as u32 == NIN_BALLOONUSERCLICK {
        restore_window();
        return 0;
    }
    if message == WM_NCDESTROY {
        unsafe { RemoveWindowSubclass(hwnd, Some(tray_subclass), id) };
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

pub(crate) fn notify_incoming(tray: &tray_icon::TrayIcon, pending: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{
            Shell_NotifyIconW, NIF_GUID, NIF_INFO, NIF_REALTIME, NIIF_INFO, NIM_MODIFY,
            NOTIFYICONDATAW,
        };

        let mut notification = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: tray.window_handle(),
            guidItem: windows_sys::core::GUID::from_u128(TRAY_GUID),
            uFlags: NIF_GUID | NIF_INFO,
            ..Default::default()
        };
        if pending {
            notification.uFlags |= NIF_REALTIME;
            notification.dwInfoFlags = NIIF_INFO;
            let title = wide("Ara");
            let body = wide("有文件等待接收。打开 Ara 查看。");
            notification.szInfoTitle[..title.len()].copy_from_slice(&title);
            notification.szInfo[..body.len()].copy_from_slice(&body);
        }
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &notification) };
    }
    #[cfg(not(windows))]
    let _ = (tray, pending);
}

pub(crate) fn make_tray_icon() -> Option<tray_icon::TrayIcon> {
    let result: Result<tray_icon::TrayIcon, String> = (|| {
        let icon =
            tray_icon::Icon::from_rgba(ICON_RGBA.to_vec(), 32, 32).map_err(|e| e.to_string())?;
        let builder = tray_icon::TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Ara · 点击恢复窗口");
        #[cfg(windows)]
        let builder = builder.with_guid(TRAY_GUID);
        let tray = builder.build().map_err(|e| e.to_string())?;
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::UI::Shell::SetWindowSubclass(
                tray.window_handle(),
                Some(tray_subclass),
                1,
                0,
            );
        }
        Ok(tray)
    })();
    if let Err(e) = &result {
        eprintln!("tray icon failed: {e}");
    }
    result.ok()
}

pub(crate) fn setup_tray_events() {
    tray_icon::TrayIconEvent::set_event_handler(Some(|ev| {
        let restore = matches!(
            ev,
            tray_icon::TrayIconEvent::DoubleClick {
                button: tray_icon::MouseButton::Left,
                ..
            } | tray_icon::TrayIconEvent::Click {
                button: tray_icon::MouseButton::Left,
                button_state: tray_icon::MouseButtonState::Up,
                ..
            }
        );
        if restore {
            #[cfg(windows)]
            restore_window();
        }
    }));
}
