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

#[cfg(target_os = "windows")]
pub(crate) fn ensure_admin() {
    if is_admin() || std::env::var_os("ARA_NO_ELEVATE").is_some() {
        return;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, flags: u32) -> i32;
    }
    let text = wide(
        "Ara 需要管理员权限才能创建虚拟网卡（TUN）。\n点“确定”请求管理员权限并重启；点“取消”以受限模式启动（只能管理房间，无法建立虚拟网卡）。",
    );
    let caption = wide("Ara 需要管理员权限");
    if unsafe { MessageBoxW(0, text.as_ptr(), caption.as_ptr(), 0x31) } == 1 {
        if let Ok(exe) = std::env::current_exe() {
            let file = wide(&exe.to_string_lossy());
            let op = wide("runas");
            unsafe {
                let result = ShellExecuteW(
                    0,
                    op.as_ptr(),
                    file.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    1,
                );
                if result > 32 {
                    std::process::exit(0);
                }
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn ensure_admin() {}

pub(crate) fn make_tray_icon() -> Option<tray_icon::TrayIcon> {
    let result: Result<tray_icon::TrayIcon, String> = (|| {
        let icon =
            tray_icon::Icon::from_rgba(ICON_RGBA.to_vec(), 32, 32).map_err(|e| e.to_string())?;
        tray_icon::TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Ara · 点击恢复窗口")
            .build()
            .map_err(|e| e.to_string())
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
            #[cfg(target_os = "windows")]
            {
                use std::ffi::OsStr;
                use std::os::windows::ffi::OsStrExt;
                #[link(name = "user32")]
                extern "system" {
                    fn FindWindowW(class: *const u16, title: *const u16) -> isize;
                    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
                    fn SetForegroundWindow(hwnd: isize) -> i32;
                }
                let title: Vec<u16> = OsStr::new("Ara")
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
                if hwnd != 0 {
                    unsafe {
                        ShowWindow(hwnd, 9);
                        SetForegroundWindow(hwnd);
                    }
                }
            }
        }
    }));
}
