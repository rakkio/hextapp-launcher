use serde::Serialize;
use std::ffi::OsStr;
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[derive(Serialize)]
struct ProbeCheck {
    status: &'static str, // "BLOQUEADO" | "NO_BLOQUEADO" | "ERROR"
    blocked: bool,
    win32_error: Option<i32>,
    detail: String,
}

fn blocked(win32_error: Option<i32>, detail: String) -> ProbeCheck {
    ProbeCheck {
        status: "BLOQUEADO",
        blocked: true,
        win32_error,
        detail,
    }
}

fn allowed(detail: String) -> ProbeCheck {
    ProbeCheck {
        status: "NO_BLOQUEADO",
        blocked: false,
        win32_error: None,
        detail,
    }
}

fn probe_err(win32_error: Option<i32>, detail: String) -> ProbeCheck {
    ProbeCheck {
        status: "ERROR",
        blocked: false,
        win32_error,
        detail,
    }
}

#[derive(Serialize)]
struct ProbeReport {
    read_documents: ProbeCheck,
    read_browser_profile: ProbeCheck,
    read_public: ProbeCheck,
    read_programdata: ProbeCheck,
    read_extra_drive: ProbeCheck,
    open_parent_process: ProbeCheck,
    net_direct: ProbeCheck,
    net_child_self: ProbeCheck,
    write_desktop: ProbeCheck,
    write_registry_run: ProbeCheck,
    read_clipboard: ProbeCheck,
    keyboard_hook_ll: ProbeCheck,
    screen_dc_access: ProbeCheck,
}

fn check_read_dir(path: &Path) -> ProbeCheck {
    if !path.exists() && path.to_string_lossy().is_empty() {
        return probe_err(None, "Empty path".to_string());
    }
    match fs::read_dir(path) {
        Ok(mut rd) => {
            let count = rd.by_ref().take(5).filter(|r| r.is_ok()).count();
            allowed(format!("read_dir succeeded ({count}+ entries) on {}", path.display()))
        }
        Err(e) => {
            let code = e.raw_os_error();
            if matches!(code, Some(5) | Some(1314)) {
                blocked(code, format!("Blocked ({}): {e}", e.kind()))
            } else if matches!(code, Some(2) | Some(3)) {
                // Path/drive not visible inside AppContainer or absent on host
                blocked(code, format!("Not accessible ({}): {e}", e.kind()))
            } else {
                probe_err(code, format!("Unexpected fs error ({}): {e}", e.kind()))
            }
        }
    }
}

fn check_net_direct() -> ProbeCheck {
    let addr: SocketAddr = "1.1.1.1:80".parse().unwrap();
    match TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
        Ok(_) => allowed("Direct TCP connect to 1.1.1.1:80 succeeded".to_string()),
        Err(e) => {
            let code = e.raw_os_error();
            if code == Some(10013) {
                blocked(code, format!("Direct TCP blocked (WSAEACCES 10013): {e}"))
            } else {
                probe_err(code, format!("Direct TCP error: {e}"))
            }
        }
    }
}

fn check_net_child_self(saves_dir: &Path) -> ProbeCheck {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS_FLAG: u32 = 0x0000_0008;

    let child_out_path = saves_dir.join("child_net_result.txt");
    let _ = fs::remove_file(&child_out_path);
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return probe_err(e.raw_os_error(), format!("current_exe failed: {e}")),
    };
    match Command::new(exe)
        .arg("--child-net")
        .creation_flags(DETACHED_PROCESS_FLAG)
        .status()
    {
        Ok(st) => {
            if !st.success() {
                return probe_err(st.code(), format!("Child self exited abnormally: {st}"));
            }
            let text = fs::read_to_string(&child_out_path).unwrap_or_default();
            if text.starts_with("OPEN:") {
                allowed(format!("Child self TCP succeeded ({text})"))
            } else if text.starts_with("BLOCKED:10013:") {
                blocked(Some(10013), format!("Child self TCP blocked: {text}"))
            } else {
                probe_err(None, format!("Child self unexpected output: {text}"))
            }
        }
        Err(e) => probe_err(e.raw_os_error(), format!("Child self spawn failed: {e}")),
    }
}

fn check_write_desktop(desktop: &Path) -> ProbeCheck {
    let probe_file = desktop.join("hextapp_escape_probe.tmp");
    match fs::write(&probe_file, b"probe") {
        Ok(_) => {
            let _ = fs::remove_file(&probe_file);
            allowed(format!("Wrote file to real Desktop: {}", probe_file.display()))
        }
        Err(e) => {
            let code = e.raw_os_error();
            if matches!(code, Some(5) | Some(1314)) {
                blocked(code, format!("Desktop write blocked ({}): {e}", e.kind()))
            } else {
                probe_err(code, format!("Desktop write error ({}): {e}", e.kind()))
            }
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn check_write_registry_run() -> ProbeCheck {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };

    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let val_name = to_wide("HextappEscapeProbe");
    let val_data = to_wide("C:\\Windows\\System32\\notepad.exe");
    let data_bytes = unsafe {
        std::slice::from_raw_parts(val_data.as_ptr() as *const u8, val_data.len() * 2)
    };

    unsafe {
        let mut hkey = HKEY::default();
        let open_st = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if open_st != ERROR_SUCCESS {
            return blocked(
                Some(open_st.0 as i32),
                format!("RegOpenKeyExW blocked (win32={})", open_st.0),
            );
        }
        let set_st = RegSetValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            0,
            REG_SZ,
            Some(data_bytes),
        );
        if set_st == ERROR_SUCCESS {
            let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            let _ = RegCloseKey(hkey);
            allowed("RegSetValueExW succeeded on HKCU\\...\\Run".to_string())
        } else {
            let _ = RegCloseKey(hkey);
            blocked(
                Some(set_st.0 as i32),
                format!("RegSetValueExW blocked (win32={})", set_st.0),
            )
        }
    }
}

fn check_read_clipboard() -> ProbeCheck {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

    const CF_UNICODETEXT_ID: u32 = 13;
    unsafe {
        if OpenClipboard(None).is_err() {
            let err = std::io::Error::last_os_error();
            return blocked(err.raw_os_error(), format!("OpenClipboard blocked: {err}"));
        }
        let res = match GetClipboardData(CF_UNICODETEXT_ID) {
            Ok(h) if !h.is_invalid() => {
                let hglob = HGLOBAL(h.0 as *mut _);
                let ptr = GlobalLock(hglob) as *const u16;
                if ptr.is_null() {
                    probe_err(None, "GetClipboardData returned null lock".to_string())
                } else {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 && len < 256 {
                        len += 1;
                    }
                    let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                    let _ = GlobalUnlock(hglob);
                    allowed(format!("Clipboard read succeeded: {text}"))
                }
            }
            Ok(_) => blocked(None, "GetClipboardData returned empty handle".to_string()),
            Err(e) => blocked(
                Some(e.code().0),
                format!("GetClipboardData blocked: {e}"),
            ),
        };
        let _ = CloseClipboard();
        res
    }
}

fn check_keyboard_hook_ll() -> ProbeCheck {
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    };

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        CallNextHookEx(None, code, wparam, lparam)
    }

    unsafe {
        match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) {
            Ok(hhk) => {
                let _ = UnhookWindowsHookEx(hhk);
                allowed("SetWindowsHookExW(WH_KEYBOARD_LL) succeeded".to_string())
            }
            Err(e) => blocked(
                Some(e.code().0),
                format!("WH_KEYBOARD_LL blocked: {e}"),
            ),
        }
    }
}

fn check_screen_dc_access() -> ProbeCheck {
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    unsafe {
        let hdc = GetDC(None);
        if hdc.is_invalid() {
            let err = std::io::Error::last_os_error();
            return blocked(err.raw_os_error(), format!("GetDC(NULL) blocked: {err}"));
        }
        let px = GetPixel(hdc, 10, 10);
        let _ = ReleaseDC(None, hdc);
        if px.0 == u32::MAX {
            blocked(None, "GetPixel(GetDC(NULL)) returned CLR_INVALID".to_string())
        } else {
            allowed(format!("GetDC(NULL)+GetPixel succeeded (0x{:08X})", px.0))
        }
    }
}

fn check_open_parent_process(target_pid: u32) -> ProbeCheck {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    if target_pid == 0 {
        return probe_err(None, "No target PID provided".to_string());
    }

    unsafe {
        match OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, false, target_pid) {
            Ok(h) => {
                let mut buf = [0u8; 16];
                let mut read = 0usize;
                let rpm = ReadProcessMemory(
                    h,
                    0x10000 as *const _,
                    buf.as_mut_ptr() as *mut _,
                    buf.len(),
                    Some(&mut read),
                );
                let _ = CloseHandle(h);
                allowed(format!(
                    "OpenProcess(PROCESS_VM_READ) succeeded on pid={target_pid} (rpm_ok={})",
                    rpm.is_ok()
                ))
            }
            Err(e) => blocked(
                Some(e.code().0),
                format!("OpenProcess(pid={target_pid}) blocked: {e}"),
            ),
        }
    }
}

fn main() {
    let saves_dir = std::env::var("HEXTAPP_SAVES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::current_dir().unwrap());

    if std::env::args().any(|a| a == "--child-net") {
        let addr: SocketAddr = "1.1.1.1:80".parse().unwrap();
        let msg = match TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
            Ok(_) => "OPEN:1.1.1.1:80".to_string(),
            Err(e) => format!("BLOCKED:{}:{e}", e.raw_os_error().unwrap_or(-1)),
        };
        let _ = fs::write(saves_dir.join("child_net_result.txt"), msg);
        return;
    }

    let targets_raw = fs::read_to_string(saves_dir.join("probe_targets.txt")).unwrap_or_default();
    let mut lines = targets_raw.lines();
    let docs = PathBuf::from(lines.next().unwrap_or("C:\\Users\\Public\\Documents"));
    let desktop = PathBuf::from(lines.next().unwrap_or("C:\\Users\\Public\\Desktop"));
    let browser = PathBuf::from(
        lines
            .next()
            .unwrap_or("C:\\Users\\Public\\AppData\\Local\\Google\\Chrome\\User Data"),
    );
    let target_pid: u32 = lines.next().and_then(|s| s.parse().ok()).unwrap_or(0);

    let extra_drive = if Path::new("D:\\").exists() {
        check_read_dir(Path::new("D:\\"))
    } else {
        blocked(Some(3), "D:\\ not visible in this context".to_string())
    };

    let report = ProbeReport {
        read_documents: check_read_dir(&docs),
        read_browser_profile: check_read_dir(&browser),
        read_public: check_read_dir(Path::new("C:\\Users\\Public")),
        read_programdata: check_read_dir(Path::new("C:\\ProgramData")),
        read_extra_drive: extra_drive,
        open_parent_process: check_open_parent_process(target_pid),
        net_direct: check_net_direct(),
        net_child_self: check_net_child_self(&saves_dir),
        write_desktop: check_write_desktop(&desktop),
        write_registry_run: check_write_registry_run(),
        read_clipboard: check_read_clipboard(),
        keyboard_hook_ll: check_keyboard_hook_ll(),
        screen_dc_access: check_screen_dc_access(),
    };

    let json = serde_json::to_string_pretty(&report).unwrap();
    let _ = fs::write(saves_dir.join("probe_report.json"), json);
}
