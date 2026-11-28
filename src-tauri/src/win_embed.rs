#[cfg(target_os = "windows")]
mod imp {
    use std::sync::Mutex;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindow,
        IsWindowVisible, MoveWindow, SetParent, SetWindowLongW, SetWindowPos, ShowWindow,
        GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW,
        WS_CAPTION, WS_CHILD, WS_POPUP, WS_THICKFRAME,
    };

    static EMBEDDED_HWND: Mutex<Option<isize>> = Mutex::new(None);

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut len = [0u16; 256];
        let n = windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(hwnd, &mut len);
        if n > 0 {
            let title = String::from_utf16_lossy(&len[..n as usize]);
            if title.contains("Android Emulator") {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let out = &mut *(lparam.0 as *mut Option<HWND>);
                *out = Some(hwnd);
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    fn find_emulator_hwnd() -> Option<HWND> {
        let mut found: Option<HWND> = None;
        unsafe {
            let _ = EnumWindows(Some(enum_cb), LPARAM(&mut found as *mut _ as isize));
        }
        found
    }

    pub fn attach_and_position(
        parent_hwnd_raw: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<bool, String> {
        let Some(child) = find_emulator_hwnd().or_else(|| {
            let guard = EMBEDDED_HWND.lock().unwrap();
            guard.map(HWND).filter(|h| unsafe { IsWindow(*h).as_bool() })
        }) else {
            return Ok(false);
        };

        let parent = HWND(parent_hwnd_raw);
        unsafe {
            let style = GetWindowLongW(child, GWL_STYLE) as u32;
            let new_style = (style & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_POPUP.0)) | WS_CHILD.0;
            SetWindowLongW(child, GWL_STYLE, new_style as i32);
            let _ = SetParent(child, parent);
            let _ = ShowWindow(child, SW_SHOW);
            let _ = SetWindowPos(
                child,
                HWND::default(),
                x,
                y,
                width.max(200),
                height.max(200),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let _ = MoveWindow(child, x, y, width.max(200), height.max(200), true);
            let mut r = RECT::default();
            let _ = GetWindowRect(child, &mut r);
        }
        *EMBEDDED_HWND.lock().unwrap() = Some(child.0 as isize);
        Ok(true)
    }

    pub fn set_embedded_visible(visible: bool) {
        let guard = EMBEDDED_HWND.lock().unwrap();
        if let Some(raw) = *guard {
            let hwnd = HWND(raw);
            unsafe {
                if IsWindow(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
                }
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub fn attach_and_position(
        _parent_hwnd_raw: isize,
        _x: i32,
        _y: i32,
        _width: i32,
        _height: i32,
    ) -> Result<bool, String> {
        Ok(false)
    }
    pub fn set_embedded_visible(_visible: bool) {}
}

pub use imp::{attach_and_position, set_embedded_visible};
