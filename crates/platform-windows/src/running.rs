use std::collections::HashSet;
use std::mem;
use std::path::{Path, PathBuf};

use windows::core::{Interface, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetClassNameW, GetWindowLongW,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
    ShowWindowAsync, ASFW_ANY, GWL_EXSTYLE, SW_RESTORE, SW_SHOW, WS_EX_TOOLWINDOW,
};

use crate::icons_lnk::{expand_env_vars, is_system_command_host, lnk_has_arguments};
use crate::shell::{encode_wide_str, launch_path};

pub(crate) fn resolve_target_exe_name(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if ext == "exe" {
        return normalize_exe_path(path);
    }
    if ext == "lnk" {
        let resolved = resolve_lnk_target(path)?;
        let res_ext = resolved.extension()?.to_string_lossy().to_ascii_lowercase();
        if res_ext == "exe" {
            return normalize_exe_path(&resolved);
        }
    }
    None
}

pub(crate) fn query_running_exe_names() -> HashSet<String> {
    query_running_exe_paths_internal(None)
}

pub(crate) fn query_running_exe_paths_for(filter_basenames: &HashSet<String>) -> HashSet<String> {
    if filter_basenames.is_empty() {
        return HashSet::new();
    }
    query_running_exe_paths_internal(Some(filter_basenames))
}

pub(crate) fn activate_or_launch_target(path: &Path, focus_running: bool) -> Result<bool, String> {
    if focus_running && !lnk_has_arguments(path) {
        if let Some(exe_path) = resolve_target_exe_name(path) {
            let base = exe_basename_lower(&exe_path);
            if !is_system_command_host(base) {
                if let Some(hwnd) = find_window_by_exe_path(&exe_path) {
                    focus_existing_window(hwnd);
                    return Ok(true);
                }
            }
        }
    }
    launch_path(path)?;
    Ok(false)
}

fn query_running_exe_paths_internal(filter: Option<&HashSet<String>>) -> HashSet<String> {
    let mut paths = query_process_exe_paths(filter);
    let want_explorer = filter.is_none_or(|f| f.contains("explorer.exe"));
    if want_explorer {
        let ptr = &mut paths as *mut HashSet<String> as isize;
        // SAFETY: EnumWindows invokes callback synchronously while `paths` is alive on the stack.
        unsafe {
            let _ = EnumWindows(Some(collect_running_cb), LPARAM(ptr));
        }
    }
    paths
}

fn query_process_exe_paths(filter: Option<&HashSet<String>>) -> HashSet<String> {
    let mut paths = HashSet::new();
    // SAFETY: ToolHelp snapshot is closed before returning; dwSize is initialized.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return paths;
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: u32::try_from(mem::size_of::<PROCESSENTRY32W>()).unwrap_or(0),
            ..Default::default()
        };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                if pe.th32ProcessID > 4 {
                    let base = utf16_z_to_lower(&pe.szExeFile);
                    let matches = !base.is_empty()
                        && base != "explorer.exe"
                        && filter.is_none_or(|f| f.contains(&base));
                    if matches {
                        if let Some(full) = pid_exe_path(pe.th32ProcessID) {
                            paths.insert(full);
                        }
                    }
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    paths
}

fn utf16_z_to_lower(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).to_ascii_lowercase()
}

fn focus_existing_window(hwnd: HWND) {
    // SAFETY: Non-blocking ShowWindowAsync avoids cross-thread input deadlocks on foreign windows.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindowAsync(hwnd, SW_SHOW);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
    }
}

struct FindWindowCtx<'a> {
    target_path: &'a str,
    found: Option<HWND>,
}

fn find_window_by_exe_path(target_path: &str) -> Option<HWND> {
    let mut ctx = FindWindowCtx {
        target_path,
        found: None,
    };
    let ptr = &mut ctx as *mut FindWindowCtx<'_> as isize;
    // SAFETY: EnumWindows executes synchronously while `ctx` stays pinned on the stack.
    unsafe {
        let _ = EnumWindows(Some(find_window_cb), LPARAM(ptr));
    }
    ctx.found
}

unsafe extern "system" fn collect_running_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !is_app_window(hwnd) {
        return BOOL(1);
    }
    if let Some(exe_path) = hwnd_exe_path(hwnd) {
        if exe_basename_lower(&exe_path) == "explorer.exe" {
            let set = &mut *(lparam.0 as *mut HashSet<String>);
            set.insert(exe_path);
        }
    }
    BOOL(1)
}

unsafe extern "system" fn find_window_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !is_app_window(hwnd) {
        return BOOL(1);
    }
    let ctx = &mut *(lparam.0 as *mut FindWindowCtx<'_>);
    if let Some(exe_path) = hwnd_exe_path(hwnd) {
        if exe_path == ctx.target_path {
            ctx.found = Some(hwnd);
            return BOOL(0);
        }
    }
    BOOL(1)
}

unsafe fn is_app_window(hwnd: HWND) -> bool {
    if !IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
        return false;
    }
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex & WS_EX_TOOLWINDOW.0) != 0 {
        return false;
    }
    if GetWindowTextLengthW(hwnd) <= 0 {
        return false;
    }
    let mut cls = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut cls);
    if len > 0 {
        let name = String::from_utf16_lossy(&cls[..len as usize]);
        if matches!(
            name.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "NotifyIconOverflowWindow"
        ) {
            return false;
        }
    }
    true
}

unsafe fn hwnd_exe_path(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return None;
    }
    pid_exe_path(pid)
}

unsafe fn pid_exe_path(pid: u32) -> Option<String> {
    let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = [0u16; 520];
    let mut len = u32::try_from(buf.len()).unwrap_or(520);
    let ok =
        QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .is_ok();
    let _ = CloseHandle(proc);
    if !ok || len == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
    normalize_exe_path_str(&full)
}

fn normalize_exe_path(path: &Path) -> Option<String> {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    normalize_exe_path_str(&canon.to_string_lossy())
}

fn normalize_exe_path_str(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clean = if let Some(unc) = trimmed.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed).to_owned()
    };
    let norm = clean.replace('/', "\\").to_ascii_lowercase();
    (!norm.is_empty()).then_some(norm)
}

fn exe_basename_lower(norm_path: &str) -> &str {
    norm_path.rsplit('\\').next().unwrap_or(norm_path)
}

pub(crate) fn resolve_lnk_target(lnk_path: &Path) -> Option<PathBuf> {
    let wide = encode_wide_str(&lnk_path.to_string_lossy());
    // SAFETY: Standard COM IShellLinkW resolution with balanced CoInitializeEx/CoUninitialize.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = init.is_ok();
        let result = (|| -> Option<PathBuf> {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
            let mut out = [0u16; 520];
            link.GetPath(&mut out, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .ok()?;
            let end = out.iter().position(|&c| c == 0).unwrap_or(out.len());
            if end == 0 {
                return None;
            }
            let raw = String::from_utf16_lossy(&out[..end]);
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            Some(PathBuf::from(expand_env_vars(trimmed)))
        })();
        if need_uninit {
            CoUninitialize();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{exe_basename_lower, normalize_exe_path_str};

    #[test]
    fn portable_instances_produce_distinct_normalized_paths() {
        let tg1 = normalize_exe_path_str(r"\\?\D:\Apps\TG1\Telegram.exe");
        let tg2 = normalize_exe_path_str(r"D:/Apps/TG2/Telegram.exe");
        let tg1_win32 = normalize_exe_path_str(r"d:\apps\tg1\telegram.exe");
        assert_eq!(tg1, tg1_win32);
        assert_ne!(tg1, tg2);
        let base = tg1.as_deref().map(exe_basename_lower);
        assert_eq!(base, Some("telegram.exe"));
    }
}
