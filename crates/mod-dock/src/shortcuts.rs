use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::DockConfig;
use crate::portable::{resolve_portable_path, to_portable_path};

fn base_dir_from_data_subdir(subdir: &Path) -> PathBuf {
    subdir
        .parent()
        .and_then(Path::parent)
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

pub fn shortcuts_dir_for_config(docks_cfg: &Path) -> PathBuf {
    if let Some(cfg_dir) = docks_cfg.parent() {
        if cfg_dir.file_name().is_some_and(|n| n == "config") {
            if let Some(data_dir) = cfg_dir.parent() {
                return data_dir.join("shortcuts");
            }
        }
        return cfg_dir.join("shortcuts");
    }
    PathBuf::from("data").join("shortcuts")
}

pub fn is_shortcut_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url"))
}

pub fn is_inside_dir(path: &Path, dir: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let dir_s = norm(dir);
    if dir_s.is_empty() {
        return false;
    }
    let path_s = norm(path);
    path_s.starts_with(&format!("{dir_s}\\"))
}

/// Copies dropped `.lnk` / `.url` files into portable `data/shortcuts/` so deleting
/// the original desktop shortcut never breaks the dock item.
pub fn localize_shortcut_path(source: &Path, shortcuts_dir: &Path) -> PathBuf {
    if !is_shortcut_file(source) || !source.is_file() || is_inside_dir(source, shortcuts_dir) {
        return source.to_path_buf();
    }
    if fs::create_dir_all(shortcuts_dir).is_err() {
        return source.to_path_buf();
    }
    let Ok(src_bytes) = fs::read(source) else {
        return source.to_path_buf();
    };
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("lnk")
        .to_ascii_lowercase();
    let stem = sanitize_stem(
        source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("shortcut"),
    );

    for idx in 1u32..=999 {
        let name = if idx == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{idx}.{ext}")
        };
        let candidate = shortcuts_dir.join(&name);
        if candidate.exists() {
            if fs::read(&candidate).is_ok_and(|b| b == src_bytes) {
                return candidate;
            }
            continue;
        }
        if fs::write(&candidate, &src_bytes).is_ok() {
            return candidate;
        }
        break;
    }
    source.to_path_buf()
}

pub fn localize_existing_docks(configs: &mut [DockConfig], shortcuts_dir: &Path) -> bool {
    let base_dir = base_dir_from_data_subdir(shortcuts_dir);
    let mut changed = false;
    for dock in configs {
        for item in &mut dock.items {
            if item.is_separator() {
                continue;
            }
            let resolved = resolve_portable_path(&item.target, &base_dir);
            if is_shortcut_file(&resolved)
                && !is_inside_dir(&resolved, shortcuts_dir)
                && resolved.is_file()
            {
                let localized = localize_shortcut_path(&resolved, shortcuts_dir);
                let portable = to_portable_path(&localized, &base_dir);
                if portable != item.target {
                    item.target = portable;
                    changed = true;
                }
            }
        }
    }
    changed
}

pub fn cleanup_unused_shortcuts(configs: &[DockConfig], shortcuts_dir: &Path) {
    let Ok(entries) = fs::read_dir(shortcuts_dir) else {
        return;
    };
    let base_dir = base_dir_from_data_subdir(shortcuts_dir);
    let mut referenced = HashSet::new();
    for dock in configs {
        for item in &dock.items {
            if item.is_separator() {
                continue;
            }
            let resolved = resolve_portable_path(&item.target, &base_dir);
            if is_inside_dir(&resolved, shortcuts_dir) {
                if let Some(name) = resolved.file_name().and_then(|n| n.to_str()) {
                    referenced.insert(name.to_ascii_lowercase());
                }
            }
        }
    }
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_shortcut_file(&path) {
            continue;
        }
        let keep = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| referenced.contains(&n.to_ascii_lowercase()));
        if !keep {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn folders_dir_for_config(docks_cfg: &Path) -> PathBuf {
    if let Some(cfg_dir) = docks_cfg.parent() {
        if cfg_dir.file_name().is_some_and(|n| n == "config") {
            if let Some(data_dir) = cfg_dir.parent() {
                return data_dir.join("folders");
            }
        }
        return cfg_dir.join("folders");
    }
    PathBuf::from("data").join("folders")
}

pub fn create_dock_folder(folders_dir: &Path) -> Result<(String, PathBuf), String> {
    fs::create_dir_all(folders_dir).map_err(|e| format!("create folders dir: {e}"))?;
    for idx in 1u32..=999 {
        let candidate = folders_dir.join(format!("folder-{idx}"));
        if !candidate.exists() {
            fs::create_dir_all(&candidate).map_err(|e| format!("create dock folder: {e}"))?;
            return Ok((format!("Папка {idx}"), candidate));
        }
    }
    Err("Достигнут лимит папок дока".to_owned())
}

pub fn is_shortcut_only_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut shortcut_count = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let lower = name.to_ascii_lowercase();
        if name.starts_with('.') || lower == "desktop.ini" || lower == "thumbs.db" {
            continue;
        }
        if !path.is_file() || !is_shortcut_file(&path) {
            return false;
        }
        shortcut_count += 1;
        if shortcut_count > 64 {
            return false;
        }
    }
    shortcut_count > 0
}

pub fn import_shortcut_dir(src_dir: &Path, folders_dir: &Path) -> Option<PathBuf> {
    if !is_shortcut_only_dir(src_dir) || is_inside_dir(src_dir, folders_dir) {
        return None;
    }
    fs::create_dir_all(folders_dir).ok()?;
    let stem = sanitize_stem(
        src_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("folder"),
    );
    let mut dest = None;
    for idx in 1u32..=999 {
        let name = if idx == 1 {
            stem.clone()
        } else {
            format!("{stem}-{idx}")
        };
        let candidate = folders_dir.join(name);
        if !candidate.exists() {
            if fs::create_dir_all(&candidate).is_ok() {
                dest = Some(candidate);
            }
            break;
        }
    }
    let dest_dir = dest?;
    let Ok(entries) = fs::read_dir(src_dir) else {
        return Some(dest_dir);
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && is_shortcut_file(&p) {
            let _ = localize_shortcut_path(&p, &dest_dir);
        }
    }
    Some(dest_dir)
}

pub fn cleanup_unused_folders(configs: &[DockConfig], folders_dir: &Path) {
    let Ok(entries) = fs::read_dir(folders_dir) else {
        return;
    };
    let base_dir = base_dir_from_data_subdir(folders_dir);
    let mut referenced = HashSet::new();
    for dock in configs {
        for item in &dock.items {
            if item.is_separator() {
                continue;
            }
            let resolved = resolve_portable_path(&item.target, &base_dir);
            if is_inside_dir(&resolved, folders_dir) {
                if let Some(name) = resolved.file_name().and_then(|n| n.to_str()) {
                    referenced.insert(name.to_ascii_lowercase());
                }
            }
        }
    }
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let keep = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| referenced.contains(&n.to_ascii_lowercase()));
        if !keep {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn sanitize_stem(raw: &str) -> String {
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
        "shortcut".to_owned()
    } else {
        trimmed.chars().take(64).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DockItem;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("asrbox_sc_{tag}_{nanos}"));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn lnk_shortcut_is_copied_and_survives_source_deletion() {
        let root = make_temp_dir("copy");
        let desktop = root.join("desktop");
        let shortcuts = root.join("data").join("shortcuts");
        let _ = fs::create_dir_all(&desktop);
        let src = desktop.join("Telegram.lnk");
        let _ = fs::write(&src, b"fake-lnk-payload-v1");

        let localized = localize_shortcut_path(&src, &shortcuts);
        assert!(is_inside_dir(&localized, &shortcuts));
        assert!(localized.is_file());

        let _ = fs::remove_file(&src);
        assert!(!src.exists());
        let saved = fs::read(&localized).ok();
        assert_eq!(saved.as_deref(), Some(&b"fake-lnk-payload-v1"[..]));

        let exe = desktop.join("app.exe");
        let _ = fs::write(&exe, b"MZ");
        assert_eq!(localize_shortcut_path(&exe, &shortcuts), exe);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_deletes_unreferenced_shortcuts_only() {
        let root = make_temp_dir("clean");
        let shortcuts = root.join("shortcuts");
        let _ = fs::create_dir_all(&shortcuts);
        let keep = shortcuts.join("Keep.lnk");
        let orphan = shortcuts.join("Orphan.lnk");
        let _ = fs::write(&keep, b"a");
        let _ = fs::write(&orphan, b"b");

        let mut dock = DockConfig::new(1, "Док 1");
        if let Ok(item) = DockItem::from_dropped_path(1, keep.clone()) {
            dock.items.push(item);
        }
        cleanup_unused_shortcuts(&[dock], &shortcuts);

        assert!(keep.exists());
        assert!(!orphan.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn shortcut_only_folder_imports_and_cleans_up() {
        let root = make_temp_dir("folders");
        let desktop_dir = root.join("Игры");
        let folders_dir = root.join("data").join("folders");
        let _ = fs::create_dir_all(&desktop_dir);
        let _ = fs::write(desktop_dir.join("Game.lnk"), b"lnk-bytes");
        assert!(is_shortcut_only_dir(&desktop_dir));

        let imported = import_shortcut_dir(&desktop_dir, &folders_dir);
        assert!(imported.is_some());
        if let Some(dir) = imported {
            let _ = fs::remove_dir_all(&desktop_dir);
            assert!(dir.join("Game.lnk").is_file());
            cleanup_unused_folders(&[], &folders_dir);
            assert!(!dir.exists());
        }
        let _ = fs::remove_dir_all(&root);
    }
}
