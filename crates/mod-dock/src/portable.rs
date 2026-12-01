use std::path::{Path, PathBuf};

use crate::config::{DockConfig, IconSource};

const DATA_SHORTCUTS_MARK: &str = "\\data\\shortcuts\\";
const DATA_FOLDERS_MARK: &str = "\\data\\folders\\";
const DATA_MARK: &str = "\\data\\";

/// Returns the portable app root directory (parent of `data/`) from `data/config/docks.cfg`.
pub fn portable_base_dir(docks_cfg: &Path) -> PathBuf {
    if let Some(cfg_dir) = docks_cfg.parent() {
        if cfg_dir.file_name().is_some_and(|n| n == "config") {
            if let Some(data_dir) = cfg_dir.parent() {
                if let Some(root) = data_dir.parent() {
                    if !root.as_os_str().is_empty() {
                        return root.to_path_buf();
                    }
                }
                return data_dir.to_path_buf();
            }
        }
        if !cfg_dir.as_os_str().is_empty() {
            return cfg_dir.to_path_buf();
        }
    }
    PathBuf::from(".")
}

/// Returns `true` for Windows virtual shell namespaces (`shell:...`, `::{CLSID}`) or URI schemes
/// that must never be joined onto the app directory.
pub fn is_virtual_shell_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.starts_with("::{") || trimmed.starts_with("shell:") {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("shell:")
        || lower.starts_with("ms-settings:")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
}

/// Converts paths inside `base_dir/data/` into portable relative paths (`data/...`).
pub fn to_portable_path(path: &Path, base_dir: &Path) -> PathBuf {
    if is_virtual_shell_path(path) || !path.is_absolute() {
        return path.to_path_buf();
    }
    let data_dir = base_dir.join("data");
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let data_norm = norm(&data_dir);
    let path_raw = path.to_string_lossy().replace('/', "\\");
    let path_norm = path_raw.to_ascii_lowercase();
    let prefix = format!("{data_norm}\\");
    if !data_norm.is_empty() && path_norm.starts_with(&prefix) {
        let tail = &path_raw[prefix.len()..];
        if !tail.is_empty() {
            return join_rel_parts("data", tail);
        }
    }
    path.to_path_buf()
}

/// Resolves relative `data/...` paths against `base_dir` and auto-recovers relocated
/// absolute paths pointing into an old copy of `...\data\shortcuts\` or `...\data\folders\`.
pub fn resolve_portable_path(path: &Path, base_dir: &Path) -> PathBuf {
    if is_virtual_shell_path(path) {
        return path.to_path_buf();
    }
    if !path.is_absolute() {
        let joined = base_dir.join(path);
        if joined.exists() {
            return joined;
        }
        return path.to_path_buf();
    }
    if path.exists() {
        return path.to_path_buf();
    }
    if let Some(rel) = extract_relocated_data_rel(path) {
        let candidate = base_dir.join(&rel);
        if candidate.exists() {
            return candidate;
        }
    }
    path.to_path_buf()
}

/// Normalizes internal shortcut/folder/icon paths in all docks to portable relative `data/...`
/// and repairs relocated absolute paths from previous app locations.
pub fn normalize_docks_portable_paths(configs: &mut [DockConfig], docks_cfg: &Path) -> bool {
    let base_dir = portable_base_dir(docks_cfg);
    let mut changed = false;
    for cfg in configs.iter_mut() {
        for item in &mut cfg.items {
            if item.is_separator() || item.target.as_os_str().is_empty() {
                continue;
            }
            if let Some(next) = normalize_single_path(&item.target, &base_dir) {
                item.target = next;
                changed = true;
            }
            if let IconSource::CustomFile(ref mut icon_path) = item.icon {
                if let Some(next) = normalize_single_path(icon_path, &base_dir) {
                    *icon_path = next;
                    changed = true;
                }
            }
        }
    }
    changed
}

fn normalize_single_path(path: &Path, base_dir: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let rel = to_portable_path(path, base_dir);
    if !rel.is_absolute() {
        return Some(rel);
    }
    if !path.exists() {
        if let Some(recovered) = extract_relocated_data_rel(path) {
            if base_dir.join(&recovered).exists() {
                return Some(recovered);
            }
        }
    }
    None
}

fn extract_relocated_data_rel(path: &Path) -> Option<PathBuf> {
    let raw = path.to_string_lossy().replace('/', "\\");
    let lower = raw.to_ascii_lowercase();
    for (mark, sub) in [
        (DATA_SHORTCUTS_MARK, "data\\shortcuts"),
        (DATA_FOLDERS_MARK, "data\\folders"),
        (DATA_MARK, "data"),
    ] {
        if let Some(pos) = lower.rfind(mark) {
            let tail = raw[pos + mark.len()..].trim_matches('\\');
            if !tail.is_empty() {
                return Some(join_rel_parts(sub, tail));
            }
        }
    }
    None
}

fn join_rel_parts(prefix: &str, tail: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for seg in prefix.split('\\').chain(tail.split('\\')) {
        if !seg.is_empty() && seg != "." && seg != ".." {
            out.push(seg);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::config::DockItem;

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("asrbox_port_{tag}_{nanos}"));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn relocated_absolute_shortcut_and_folder_paths_auto_recover() {
        let new_root = make_temp_dir("reloc");
        let cfg_dir = new_root.join("data").join("config");
        let sc_dir = new_root.join("data").join("shortcuts");
        let f_dir = new_root.join("data").join("folders").join("folder-1");
        let _ = fs::create_dir_all(&cfg_dir);
        let _ = fs::create_dir_all(&sc_dir);
        let _ = fs::create_dir_all(&f_dir);
        let _ = fs::write(sc_dir.join("App.lnk"), b"lnk-data");

        let docks_cfg = cfg_dir.join("docks.cfg");
        let old_sc = PathBuf::from(r"C:\OldLocation\asrbox\data\shortcuts\App.lnk");
        let old_folder = PathBuf::from(r"C:\OldLocation\asrbox\data\folders\folder-1");

        let mut dock = DockConfig::new(1, "Док 1");
        if let Ok(item) = DockItem::from_dropped_path(1, old_sc) {
            dock.items.push(item);
        }
        if let Ok(item) = DockItem::from_dropped_path(2, old_folder) {
            dock.items.push(item);
        }
        let mut docks = vec![dock];
        assert!(normalize_docks_portable_paths(&mut docks, &docks_cfg));
        assert!(!docks[0].items[0].target.is_absolute());
        assert!(!docks[0].items[1].target.is_absolute());

        let base = portable_base_dir(&docks_cfg);
        assert!(resolve_portable_path(&docks[0].items[0].target, &base).is_file());
        assert!(resolve_portable_path(&docks[0].items[1].target, &base).is_dir());

        let _ = fs::remove_dir_all(&new_root);
    }

    #[test]
    fn virtual_shell_paths_stay_intact() {
        let base = PathBuf::from(r"D:\Portable\asrbox");
        let pc = PathBuf::from("shell:MyComputerFolder");
        let bin = PathBuf::from("::{645FF040-5081-101B-9F08-00AA002F954E}");
        assert_eq!(resolve_portable_path(&pc, &base), pc);
        assert_eq!(resolve_portable_path(&bin, &base), bin);
        assert_eq!(to_portable_path(&pc, &base), pc);
        assert_eq!(to_portable_path(&bin, &base), bin);
    }
}
