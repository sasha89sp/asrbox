pub mod config;
pub mod labels;
pub mod portable;
pub mod shortcuts;
pub mod storage;

use std::path::PathBuf;

use asrbox_platform_api::{DockMenuAction, IconRequest, WidgetLayer};

pub use config::{
    DockAlignment, DockConfig, DockConfigError, DockEdge, DockId, DockItem, DockItemKind,
    DockRegistry, HoverZoomConfig, HoverZoomMode, IconSource, DEFAULT_DOCK_OPACITY,
    DRAG_HANDLE_SLOT_ID, MAX_DOCK_OPACITY, MIN_DOCK_OPACITY, SETTINGS_SLOT_ID,
};
pub use labels::{default_label_for_path, DockLabelMode};
pub use portable::{
    normalize_docks_portable_paths, portable_base_dir, resolve_portable_path, to_portable_path,
};
pub use shortcuts::{
    cleanup_unused_folders, cleanup_unused_shortcuts, create_dock_folder, folders_dir_for_config,
    import_shortcut_dir, is_inside_dir, is_shortcut_file, is_shortcut_only_dir,
    localize_existing_docks, localize_shortcut_path, shortcuts_dir_for_config,
};
pub use storage::{load_docks_from_file, parse_docks, save_docks_to_file, serialize_docks};

pub fn icon_request_for_item(item: &DockItem) -> IconRequest {
    match &item.icon {
        IconSource::AutoShell => IconRequest::AutoShell(item.target.clone()),
        IconSource::CustomFile(path) => IconRequest::CustomFile(path.clone()),
        IconSource::ExeResource { path, index } => IconRequest::ExeResource {
            path: path.clone(),
            index: *index,
        },
    }
}

pub fn apply_menu_action(
    cfg: &mut DockConfig,
    action: DockMenuAction,
    picked_icon: Option<PathBuf>,
) -> bool {
    match action {
        DockMenuAction::SetEdgeLeft => {
            cfg.edge = DockEdge::Left;
            cfg.free_pos = None;
        }
        DockMenuAction::SetEdgeRight => {
            cfg.edge = DockEdge::Right;
            cfg.free_pos = None;
        }
        DockMenuAction::SetEdgeTop => {
            cfg.edge = DockEdge::Top;
            cfg.free_pos = None;
        }
        DockMenuAction::SetEdgeBottom => {
            cfg.edge = DockEdge::Bottom;
            cfg.free_pos = None;
        }
        DockMenuAction::SetLayerWallpaper => cfg.layer = WidgetLayer::Wallpaper,
        DockMenuAction::SetLayerNormal => cfg.layer = WidgetLayer::Normal,
        DockMenuAction::SetLayerTopmost => cfg.layer = WidgetLayer::Topmost,
        DockMenuAction::SetLabelMode(idx) => cfg.label_mode = DockLabelMode::from_index(idx),
        DockMenuAction::AlignCenter => {
            cfg.alignment = DockAlignment::Center;
            cfg.free_pos = None;
        }
        DockMenuAction::ToggleLock => cfg.locked = !cfg.locked,
        DockMenuAction::ToggleLockItems => cfg.lock_items = !cfg.lock_items,
        DockMenuAction::SetOpacity(pct) => {
            cfg.opacity_percent = pct.clamp(MIN_DOCK_OPACITY, MAX_DOCK_OPACITY);
        }
        DockMenuAction::IconSizeSmall => cfg.icon_size_px = 40,
        DockMenuAction::IconSizeMedium => cfg.icon_size_px = 48,
        DockMenuAction::IconSizeLarge => cfg.icon_size_px = 64,
        DockMenuAction::ToggleHoverZoom => cfg.hover_zoom.enabled = !cfg.hover_zoom.enabled,
        DockMenuAction::ToggleRunningIndicator => {
            cfg.show_running_indicator = !cfg.show_running_indicator;
        }
        DockMenuAction::ToggleFocusRunning => {
            cfg.focus_running_window = !cfg.focus_running_window;
        }
        DockMenuAction::ToggleLaunchAnimation => {
            cfg.launch_animation_enabled = !cfg.launch_animation_enabled;
        }
        DockMenuAction::ChooseItemIcon(id) => {
            let Some(path) = picked_icon else {
                return false;
            };
            if let Some(item) = cfg.items.iter_mut().find(|i| i.id == id) {
                item.icon = IconSource::CustomFile(path);
            }
        }
        DockMenuAction::ResetItemIcon(id) => {
            if let Some(item) = cfg.items.iter_mut().find(|i| i.id == id) {
                item.icon = IconSource::AutoShell;
            }
        }
        DockMenuAction::RemoveItem(id) => cfg.items.retain(|i| i.id != id),
        DockMenuAction::AddSeparator => {
            let id = cfg.next_item_id();
            cfg.items.push(DockItem::separator(id));
        }
        DockMenuAction::ToggleSettingsButton => {
            cfg.show_settings_button = !cfg.show_settings_button;
        }
        DockMenuAction::OpenItemFolder(_)
        | DockMenuAction::RenameItem(_)
        | DockMenuAction::AddFolder
        | DockMenuAction::AddFilesToFolder(_)
        | DockMenuAction::OpenSettings
        | DockMenuAction::OpenDockConfig
        | DockMenuAction::ReloadDockConfig
        | DockMenuAction::AddNewDock
        | DockMenuAction::RemoveDock => return false,
    }
    true
}
