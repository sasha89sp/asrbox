use std::fs;
use std::path::{Path, PathBuf};

use asrbox_platform_api::{
    FluentMenuItem, FluentMenuSpec, FluentPalette, PixelPoint, PixelRect,
};
use windows::Win32::Foundation::{HINSTANCE, HWND};

use crate::fluent_menu::show_fluent_menu;

const CMD_ENTRY_OPEN: u32 = 301;
const CMD_ENTRY_MOVE_TO_DOCK: u32 = 302;
const CMD_ENTRY_RENAME: u32 = 303;
const CMD_ENTRY_OPEN_LOC: u32 = 304;
const CMD_ENTRY_DELETE: u32 = 305;

const DOCK_DROP_MARGIN_PX: i32 = 36;

#[derive(Debug, Clone, Copy)]
pub struct DockDropZone {
    pub dock_id: u64,
    pub rect: PixelRect,
    pub lock_items: bool,
}

#[derive(Debug, Clone)]
pub enum FolderPopupOutcome {
    None,
    Launch(PathBuf),
    MoveToDock {
        entry_path: PathBuf,
        display_name: String,
        target_dock_id: u64,
        drop_screen_pt: Option<PixelPoint>,
    },
    RenameEntry {
        entry_path: PathBuf,
        display_name: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderEntryCmd {
    None,
    Open,
    MoveToDock,
    Rename,
    OpenLocation,
    Delete,
}

pub(crate) fn show_folder_entry_context_menu(
    hinstance: HINSTANCE,
    screen_pt: PixelPoint,
    can_move_to_dock: bool,
    palette: FluentPalette,
) -> Result<FolderEntryCmd, String> {
    let spec = FluentMenuSpec {
        quick_row: Vec::new(),
        items: vec![
            act(CMD_ENTRY_OPEN, "Открыть", Some("▶"), true),
            act(
                CMD_ENTRY_MOVE_TO_DOCK,
                "Вынести на док-панель",
                Some("↗"),
                can_move_to_dock,
            ),
            act(CMD_ENTRY_RENAME, "Переименовать...", Some("✎"), true),
            act(
                CMD_ENTRY_OPEN_LOC,
                "Открыть расположение файла",
                Some("📂"),
                true,
            ),
            FluentMenuItem::Separator,
            act(CMD_ENTRY_DELETE, "Удалить из папки", Some("✕"), true),
        ],
        min_width: 224,
    };
    let chosen = show_fluent_menu(hinstance, HWND::default(), screen_pt, &spec, palette)?;
    Ok(match chosen {
        Some(CMD_ENTRY_OPEN) => FolderEntryCmd::Open,
        Some(CMD_ENTRY_MOVE_TO_DOCK) => FolderEntryCmd::MoveToDock,
        Some(CMD_ENTRY_RENAME) => FolderEntryCmd::Rename,
        Some(CMD_ENTRY_OPEN_LOC) => FolderEntryCmd::OpenLocation,
        Some(CMD_ENTRY_DELETE) => FolderEntryCmd::Delete,
        _ => FolderEntryCmd::None,
    })
}

fn act(id: u32, label: &str, icon: Option<&str>, enabled: bool) -> FluentMenuItem {
    FluentMenuItem::Action {
        id,
        label: label.to_owned(),
        icon: icon.map(ToOwned::to_owned),
        shortcut: None,
        checked: false,
        enabled,
    }
}

pub(crate) fn find_dock_drop_zone(zones: &[DockDropZone], pt: PixelPoint) -> Option<DockDropZone> {
    let mut best: Option<(i32, DockDropZone)> = None;
    for &z in zones {
        let d = rect_distance(z.rect, pt);
        if d <= DOCK_DROP_MARGIN_PX && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, z));
        }
    }
    best.map(|(_, z)| z)
}

pub(crate) fn remove_folder_entry_on_disk(path: &Path) -> bool {
    if path.is_dir() {
        fs::remove_dir_all(path).is_ok()
    } else if path.exists() {
        fs::remove_file(path).is_ok()
    } else {
        false
    }
}

fn rect_distance(r: PixelRect, pt: PixelPoint) -> i32 {
    let x1 = r.x + r.width as i32;
    let y1 = r.y + r.height as i32;
    let dx = if pt.x < r.x {
        r.x - pt.x
    } else if pt.x > x1 {
        pt.x - x1
    } else {
        0
    };
    let dy = if pt.y < r.y {
        r.y - pt.y
    } else if pt.y > y1 {
        pt.y - y1
    } else {
        0
    };
    dx.max(dy)
}
