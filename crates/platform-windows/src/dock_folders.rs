use std::fs;
use std::path::{Path, PathBuf};

use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

use crate::icons::to_wide;
use crate::icons_lnk::has_ext;

/// Imports a dropped or selected file/shortcut into a dock folder:
/// - `.lnk` and `.url` files are copied verbatim (preserving target, args, and icon).
/// - Virtual shell paths (`shell:...`, `::{...}`) create an `explorer.exe` `.lnk` with args.
/// - URI targets (`http://`, `https://`, `ms-settings:`) create a `.url` shortcut.
/// - `.exe`, files, and subdirectories get a lightweight `.lnk` shortcut via `IShellLinkW`.
pub fn import_path_into_dock_folder(src: &Path, folder_dir: &Path) -> Result<PathBuf, String> {
    import_path_into_dock_folder_named(src, folder_dir, None)
}

pub fn import_path_into_dock_folder_named(
    src: &Path,
    folder_dir: &Path,
    preferred_name: Option<&str>,
) -> Result<PathBuf, String> {
    let raw = src.to_string_lossy();
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let is_shell_ns = lower.starts_with("shell:") || trimmed.starts_with("::{");
    let is_uri = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ms-settings:");

    if is_shell_ns {
        fs::create_dir_all(folder_dir).map_err(|e| format!("create_dir_all: {e}"))?;
        let name = preferred_name.unwrap_or("Элемент");
        return create_shell_lnk(trimmed, name, folder_dir);
    }
    if is_uri {
        fs::create_dir_all(folder_dir).map_err(|e| format!("create_dir_all: {e}"))?;
        let name = preferred_name.unwrap_or("Ссылка");
        return create_url_shortcut(trimmed, name, folder_dir);
    }

    if !src.exists() {
        return Err(format!("Путь не найден: {}", src.display()));
    }
    if same_dir(src, folder_dir) {
        return Err("Нельзя добавить папку саму в себя".to_owned());
    }
    fs::create_dir_all(folder_dir).map_err(|e| format!("create_dir_all: {e}"))?;

    if src.is_file() && (has_ext(src, "lnk") || has_ext(src, "url")) {
        return copy_shortcut_into_dir(src, folder_dir, preferred_name);
    }
    create_lnk_shortcut(src, folder_dir, preferred_name)
}

fn copy_shortcut_into_dir(
    src: &Path,
    dest_dir: &Path,
    preferred_name: Option<&str>,
) -> Result<PathBuf, String> {
    let bytes = fs::read(src).map_err(|e| format!("read shortcut: {e}"))?;
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("lnk")
        .to_ascii_lowercase();
    let raw_stem = preferred_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| src.file_stem().and_then(|s| s.to_str()))
        .unwrap_or("shortcut");
    let stem = clean_stem(raw_stem);
    for idx in 1u32..=999 {
        let name = if idx == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{idx}.{ext}")
        };
        let candidate = dest_dir.join(name);
        if candidate.exists() {
            if fs::read(&candidate).is_ok_and(|b| b == bytes) {
                return Ok(candidate);
            }
            continue;
        }
        fs::write(&candidate, &bytes).map_err(|e| format!("write shortcut: {e}"))?;
        return Ok(candidate);
    }
    Err("Не удалось сохранить ярлык в папку".to_owned())
}

fn create_url_shortcut(url: &str, name: &str, dest_dir: &Path) -> Result<PathBuf, String> {
    let stem = clean_stem(name);
    let out_path = unique_dest_path(dest_dir, &stem, "url")?;
    let body = format!("[InternetShortcut]\r\nURL={url}\r\n");
    fs::write(&out_path, body).map_err(|e| format!("write url: {e}"))?;
    Ok(out_path)
}

fn create_shell_lnk(arg: &str, name: &str, dest_dir: &Path) -> Result<PathBuf, String> {
    let stem = clean_stem(name);
    let out_path = unique_dest_path(dest_dir, &stem, "lnk")?;
    let exe = PathBuf::from(r"C:\Windows\explorer.exe");
    save_shell_link(&exe, Some(arg), None, &out_path)?;
    Ok(out_path)
}

fn create_lnk_shortcut(
    target: &Path,
    dest_dir: &Path,
    preferred_name: Option<&str>,
) -> Result<PathBuf, String> {
    let raw_stem = preferred_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if target.is_dir() {
                target.file_name().and_then(|s| s.to_str())
            } else {
                target.file_stem().and_then(|s| s.to_str())
            }
        })
        .unwrap_or("item");
    let stem = clean_stem(raw_stem);
    let out_path = unique_dest_path(dest_dir, &stem, "lnk")?;
    let work_dir = target.parent().filter(|p| p.is_dir());
    save_shell_link(target, None, work_dir, &out_path)?;
    Ok(out_path)
}

fn save_shell_link(
    target: &Path,
    args: Option<&str>,
    work_dir: Option<&Path>,
    out_path: &Path,
) -> Result<(), String> {
    let target_w = to_wide(target);
    let out_w = to_wide(out_path);
    let args_w: Option<Vec<u16>> =
        args.map(|a| a.encode_utf16().chain(std::iter::once(0)).collect());
    let work_dir_w = work_dir.map(to_wide);

    // SAFETY: Balanced STA COM init for IShellLinkW/IPersistFile; all UTF-16 slices NUL-terminated.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let res = (|| -> Result<(), String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance(ShellLink): {e}"))?;
            link.SetPath(PCWSTR(target_w.as_ptr()))
                .map_err(|e| format!("IShellLinkW::SetPath: {e}"))?;
            if let Some(ref a) = args_w {
                let _ = link.SetArguments(PCWSTR(a.as_ptr()));
            }
            if let Some(ref wd) = work_dir_w {
                let _ = link.SetWorkingDirectory(PCWSTR(wd.as_ptr()));
            }
            let persist: IPersistFile = link.cast().map_err(|e| format!("IPersistFile: {e}"))?;
            persist
                .Save(PCWSTR(out_w.as_ptr()), true)
                .map_err(|e| format!("IPersistFile::Save: {e}"))?;
            Ok(())
        })();
        if need_uninit {
            CoUninitialize();
        }
        res
    }
}

fn unique_dest_path(dest_dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, String> {
    for idx in 1u32..=999 {
        let name = if idx == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{idx}.{ext}")
        };
        let candidate = dest_dir.join(name);
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err("Достигнут лимит имён ярлыков".to_owned())
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    !norm(a).is_empty() && norm(a) == norm(b)
}

fn clean_stem(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "item".to_owned()
    } else {
        trimmed.chars().take(64).collect()
    }
}
