use std::path::Path;

#[cfg(windows)]
fn center_window_win32(window: &slint::Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    };

    let slint_handle = window.window_handle();
    let Ok(raw) = slint_handle.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(win32) = raw.as_raw() else {
        return false;
    };
    let hwnd = win32.hwnd.get() as _;

    let mut outer = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut outer) } == 0 {
        return false;
    }

    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_null() {
        return false;
    }
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return false;
    }
    let work = info.rcWork;

    let width = outer.right - outer.left;
    let height = outer.bottom - outer.top;
    let x = work.left + ((work.right - work.left) - width) / 2;
    let y = work.top + ((work.bottom - work.top) - height) / 2;

    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) != 0
    }
}

pub fn center_window(window: &slint::Window) {
    #[cfg(windows)]
    {
        let _ = center_window_win32(window);
    }
    #[cfg(not(windows))]
    {
        let _ = window;
    }
}

pub fn center_window_when_ready<T: slint::ComponentHandle + 'static>(component: &T) {
    for delay in [0u64, 80, 240] {
        let component = component.clone_strong();
        slint::Timer::single_shot(std::time::Duration::from_millis(delay), move || {
            center_window(component.window());
        });
    }
}

#[cfg(windows)]
fn bring_to_front_win32(window: &slint::Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    let slint_handle = window.window_handle();
    let Ok(raw) = slint_handle.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(win32) = raw.as_raw() else {
        return false;
    };
    let hwnd = win32.hwnd.get() as _;

    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd) != 0
    }
}

pub fn bring_to_front(window: &slint::Window) {
    #[cfg(windows)]
    {
        let _ = bring_to_front_win32(window);
    }
    #[cfg(not(windows))]
    {
        let _ = window;
    }
}

pub fn cursor_position() -> (i32, i32) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut point = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut point);
        }
        (point.x, point.y)
    }
    #[cfg(not(windows))]
    {
        (0, 0)
    }
}

pub fn open_path(path: &Path) {    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = path;
    }
}
