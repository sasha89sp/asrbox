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
/// - `.lnk` and `.url` files are copied directly (preserving target, args, and icon).
/// - `.exe`, files, and subdirectories get a lightweight `.lnk` shortcut via `IShellLinkW`.
pub fn import_path_into_dock_folder(src: &Path, folder_dir: &Path) -> Result<PathBuf, String> {
    if !src.exists() {
        return Err(format!("Путь не найден: {}", src.display()));
    }
    if same_dir(src, folder_dir) {
        return Err("Нельзя добавить папку саму в себя".to_owned());
    }
    fs::create_dir_all(folder_dir).map_err(|e| format!("create_dir_all: {e}"))?;

    if src.is_file() && (has_ext(src, "lnk") || has_ext(src, "url")) {
        return copy_shortcut_into_dir(src, folder_dir);
    }
    create_lnk_shortcut(src, folder_dir)
}

fn copy_shortcut_into_dir(src: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let bytes = fs::read(src).map_err(|e| format!("read shortcut: {e}"))?;
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("lnk")
        .to_ascii_lowercase();
    let stem = clean_stem(
        src.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("shortcut"),
    );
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

fn create_lnk_shortcut(target: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let raw_stem = if target.is_dir() {
        target.file_name().and_then(|s| s.to_str())
    } else {
        target.file_stem().and_then(|s| s.to_str())
    };
    let stem = clean_stem(raw_stem.unwrap_or("item"));
    let mut lnk_path = None;
    for idx in 1u32..=999 {
        let name = if idx == 1 {
            format!("{stem}.lnk")
        } else {
            format!("{stem}-{idx}.lnk")
        };
        let candidate = dest_dir.join(name);
        if !candidate.exists() {
            lnk_path = Some(candidate);
            break;
        }
    }
    let out_path = lnk_path.ok_or_else(|| "Достигнут лимит имён ярлыков".to_owned())?;
    let target_w = to_wide(target);
    let out_w = to_wide(&out_path);
    let work_dir_w = target.parent().filter(|p| p.is_dir()).map(to_wide);

    // SAFETY: Balanced STA COM init for IShellLinkW/IPersistFile; all UTF-16 slices NUL-terminated.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let res = (|| -> Result<(), String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance(ShellLink): {e}"))?;
            link.SetPath(PCWSTR(target_w.as_ptr()))
                .map_err(|e| format!("IShellLinkW::SetPath: {e}"))?;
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
        res?;
    }
    Ok(out_path)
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
