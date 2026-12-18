use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock};

use windows_sys::Win32::Foundation::{
    CloseHandle, BOOL, FALSE, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, MAX_PATH, TRUE, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_SZ,
};
use windows_sys::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, EnumWindows, GetMessageW,
    GetWindowThreadProcessId, IsWindowVisible, RegisterClassW, TranslateMessage, MSG,
    WM_ENDSESSION, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_WTSSESSION_CHANGE, WNDCLASSW,
    WS_OVERLAPPEDWINDOW,
};

const PBT_APMSUSPEND: u32 = 0x0004;
const PBT_APMRESUMEAUTOMATIC: u32 = 0x0012;
const WTS_SESSION_LOGOFF: u32 = 0x0006;
const WTS_SESSION_LOCK: u32 = 0x0007;

static RELOCK_CALLBACK: OnceLock<Arc<dyn Fn(&'static str) + Send + Sync>> = OnceLock::new();

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_WTSSESSION_CHANGE => {
            let code = wparam as u32;
            if code == WTS_SESSION_LOCK {
                if let Some(cb) = RELOCK_CALLBACK.get() {
                    cb("screen_lock");
                }
            } else if code == WTS_SESSION_LOGOFF {
                if let Some(cb) = RELOCK_CALLBACK.get() {
                    cb("logout");
                }
            }
            0
        }
        WM_POWERBROADCAST => {
            let code = wparam as u32;
            if code == PBT_APMSUSPEND {
                if let Some(cb) = RELOCK_CALLBACK.get() {
                    cb("sleep");
                }
            } else if code == PBT_APMRESUMEAUTOMATIC {
                if let Some(cb) = RELOCK_CALLBACK.get() {
                    cb("resume_from_sleep");
                }
            }
            1
        }
        WM_QUERYENDSESSION => {
            if let Some(cb) = RELOCK_CALLBACK.get() {
                cb("shutdown");
            }
            1 // Never block Windows shutdown/logoff
        }
        WM_ENDSESSION => {
            if wparam != 0 {
                if let Some(cb) = RELOCK_CALLBACK.get() {
                    cb("shutdown");
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn start_session_and_power_hooks(on_relock: Arc<dyn Fn(&'static str) + Send + Sync>) {
    let _ = RELOCK_CALLBACK.set(on_relock);

    std::thread::Builder::new()
        .name("typetoll-win32-hooks".into())
        .spawn(|| unsafe {
            let hinstance = GetModuleHandleW(null());
            let class_name = to_wide("TypeTollPowerSessionSink");

            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
            };

            RegisterClassW(&wc);

            // Hidden top-level window (NOT HWND_MESSAGE) so it receives
            // broadcast power/shutdown events as well as WTS session notifications.
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            );

            if hwnd.is_null() {
                tracing::error!("Failed to create hidden Win32 session/power hook window");
                return;
            }

            if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == FALSE {
                tracing::warn!("WTSRegisterSessionNotification failed");
            }

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok();
}

unsafe fn query_process_stem(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if handle.is_null() {
        return None;
    }

    let mut buf = vec![0u16; MAX_PATH as usize * 2];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(handle);

    if ok == FALSE || len == 0 {
        return None;
    }

    let path_str = String::from_utf16_lossy(&buf[..len as usize]);
    Path::new(&path_str)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
}

unsafe fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        (&mut cloaked as *mut u32).cast(),
        std::mem::size_of::<u32>() as u32,
    );
    hr == 0 && cloaked != 0
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == FALSE || is_window_cloaked(hwnd) {
        return TRUE;
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 {
        let pids = &mut *(lparam as *mut HashSet<u32>);
        pids.insert(pid);
    }
    TRUE
}

pub fn list_visible_window_executables() -> HashSet<String> {
    let mut pids: HashSet<u32> = HashSet::new();
    unsafe {
        EnumWindows(
            Some(enum_windows_proc),
            (&mut pids as *mut HashSet<u32>) as LPARAM,
        );
    }

    let mut stems = HashSet::new();
    for pid in pids {
        if let Some(stem) = unsafe { query_process_stem(pid) } {
            stems.insert(stem);
        }
    }
    stems
}

pub fn terminate_processes_by_stems(stems: &[String]) -> usize {
    if stems.is_empty() {
        return 0;
    }
    let targets: HashSet<String> = stems.iter().map(|s| s.to_ascii_lowercase()).collect();
    let mut killed = 0usize;

    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return 0;
        }

        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        if Process32FirstW(snap, &mut entry) != FALSE {
            loop {
                let nul_pos = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..nul_pos]);
                let stem = Path::new(&exe_name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();

                if targets.contains(&stem) {
                    let hproc = OpenProcess(PROCESS_TERMINATE, FALSE, entry.th32ProcessID);
                    if !hproc.is_null() {
                        if TerminateProcess(hproc, 1) != FALSE {
                            killed += 1;
                        }
                        CloseHandle(hproc);
                    }
                }

                if Process32NextW(snap, &mut entry) == FALSE {
                    break;
                }
            }
        }

        CloseHandle(snap);
    }

    killed
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let value_name = to_wide("TypeToll");

    unsafe {
        let mut hkey: HKEY = null_mut();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null(),
            0,
            KEY_SET_VALUE,
            null(),
            &mut hkey,
            null_mut(),
        );
        if status != 0 {
            return Err(format!("Failed to open startup registry key (code {})", status));
        }

        let result = if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Failed to locate executable: {}", e))?;
            let cmd = format!("\"{}\" --minimized", exe.display());
            let wide_cmd = to_wide(&cmd);
            let bytes_len = (wide_cmd.len() * std::mem::size_of::<u16>()) as u32;
            let rc = RegSetValueExW(
                hkey,
                value_name.as_ptr(),
                0,
                REG_SZ,
                wide_cmd.as_ptr().cast(),
                bytes_len,
            );
            if rc == 0 {
                Ok(())
            } else {
                Err(format!("Failed to set startup registry value (code {})", rc))
            }
        } else {
            let rc = RegDeleteValueW(hkey, value_name.as_ptr());
            // ERROR_FILE_NOT_FOUND (2) is fine when disabling
            if rc == 0 || rc == 2 {
                Ok(())
            } else {
                Err(format!("Failed to remove startup registry value (code {})", rc))
            }
        };

        RegCloseKey(hkey);
        result
    }
}
