use std::collections::HashSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use asrbox_core::{encode_worker_msg, WorkerMsg};
use asrbox_platform_api::{
    AppearanceConfig, DockMenuAction, DockMenuState, FluentMenuSpec, HttpFetchResult, IconRequest,
    LocalDateTime, PixelPoint, PixelRect, RgbaImage, WidgetLayer,
};

pub fn emit_worker_msg(msg: &WorkerMsg) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{}", encode_worker_msg(msg));
    let _ = out.flush();
}

pub fn emit_worker_log(level: &str, module: &str, message: impl Into<String>) {
    emit_worker_msg(&WorkerMsg::Log {
        level: level.to_owned(),
        module: module.to_owned(),
        message: message.into(),
    });
}

pub fn emit_open_settings(tab: &str) {
    emit_worker_msg(&WorkerMsg::OpenSettings {
        tab: tab.to_owned(),
    });
}

pub fn emit_config_changed(module: &str) {
    emit_worker_msg(&WorkerMsg::ConfigChanged {
        module: module.to_owned(),
    });
}

pub fn layer_to_idx(layer: WidgetLayer) -> i32 {
    match layer {
        WidgetLayer::Wallpaper => 0,
        WidgetLayer::Normal => 1,
        WidgetLayer::Topmost => 2,
    }
}

#[cfg(windows)]
pub fn is_parent_alive(pid: u32) -> bool {
    pid == 0 || asrbox_platform_windows::is_process_alive(pid)
}

#[cfg(not(windows))]
pub fn is_parent_alive(_pid: u32) -> bool {
    true
}

#[cfg(windows)]
pub fn local_time_now() -> LocalDateTime {
    asrbox_platform_windows::query_local_time()
}

#[cfg(not(windows))]
pub fn local_time_now() -> LocalDateTime {
    LocalDateTime {
        year: 2026,
        month: 1,
        day: 1,
        hour: 12,
        minute: 0,
        second: 0,
        utc_offset_min: 0,
    }
}

#[cfg(windows)]
pub fn primary_work_area() -> PixelRect {
    asrbox_platform_windows::primary_work_area().unwrap_or(PixelRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    })
}

#[cfg(not(windows))]
pub fn primary_work_area() -> PixelRect {
    PixelRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    }
}

#[cfg(windows)]
pub fn virtual_screen_rect() -> PixelRect {
    asrbox_platform_windows::virtual_screen_rect()
}

#[cfg(not(windows))]
pub fn virtual_screen_rect() -> PixelRect {
    primary_work_area()
}

#[cfg(windows)]
pub fn cred_load(target: &str) -> Result<Option<(String, String)>, String> {
    asrbox_platform_windows::cred_load(target)
}

#[cfg(not(windows))]
pub fn cred_load(_target: &str) -> Result<Option<(String, String)>, String> {
    Ok(None)
}

#[cfg(windows)]
pub fn http_get(url: &str, headers: &[(String, String)]) -> HttpFetchResult {
    asrbox_platform_windows::winhttp_fetch(url, headers)
}

#[cfg(not(windows))]
pub fn http_get(_url: &str, _headers: &[(String, String)]) -> HttpFetchResult {
    HttpFetchResult {
        status_code: 0,
        body: Vec::new(),
        error: Some("WinHTTP unavailable on non-Windows".to_owned()),
    }
}

#[cfg(windows)]
pub fn open_text_file(path: &Path) -> Result<(), String> {
    asrbox_platform_windows::open_in_notepad(path)
}

#[cfg(not(windows))]
pub fn open_text_file(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn open_url(url: &str) -> Result<(), String> {
    asrbox_platform_windows::open_url_str(url)
}

#[cfg(not(windows))]
pub fn open_url(_url: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn launch_system_tool(cmd: &str, args: &str) -> Result<(), String> {
    asrbox_platform_windows::launch_system_tool(cmd, args)
}

#[cfg(not(windows))]
pub fn launch_system_tool(_cmd: &str, _args: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn open_item_location(path: &Path) -> Result<(), String> {
    asrbox_platform_windows::open_item_location(path)
}

#[cfg(not(windows))]
pub fn open_item_location(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn pick_icon_file() -> Result<Option<PathBuf>, String> {
    asrbox_platform_windows::pick_icon_file()
}

#[cfg(not(windows))]
pub fn pick_icon_file() -> Result<Option<PathBuf>, String> {
    Ok(None)
}

#[cfg(windows)]
pub fn activate_or_launch(path: &Path, focus_running: bool) -> Result<bool, String> {
    asrbox_platform_windows::activate_or_launch_target(path, focus_running)
}

#[cfg(not(windows))]
pub fn activate_or_launch(_path: &Path, _focus_running: bool) -> Result<bool, String> {
    Ok(false)
}

#[cfg(windows)]
pub fn running_exe_paths(filter_basenames: &HashSet<String>) -> HashSet<String> {
    asrbox_platform_windows::query_running_exe_paths_for(filter_basenames)
}

#[cfg(not(windows))]
pub fn running_exe_paths(_filter_basenames: &HashSet<String>) -> HashSet<String> {
    HashSet::new()
}

#[cfg(windows)]
pub fn resolve_exe_name(path: &Path) -> Option<String> {
    asrbox_platform_windows::resolve_target_exe_name(path)
}

#[cfg(not(windows))]
pub fn resolve_exe_name(_path: &Path) -> Option<String> {
    None
}

#[cfg(windows)]
pub fn load_shell_icon(request: &IconRequest, target_px: u32) -> Result<RgbaImage, String> {
    use asrbox_platform_api::IconProvider;
    let provider = asrbox_platform_windows::WindowsIconProvider::new();
    provider.load_icon(request, target_px)
}

#[cfg(not(windows))]
pub fn load_shell_icon(_request: &IconRequest, _target_px: u32) -> Result<RgbaImage, String> {
    Err("icons unavailable on non-Windows".to_owned())
}

#[cfg(windows)]
pub fn show_dock_native_menu(
    hwnd_raw: isize,
    state: &DockMenuState,
    appearance: AppearanceConfig,
) -> Result<Option<DockMenuAction>, String> {
    asrbox_platform_windows::show_dock_native_menu(hwnd_raw, state, appearance)
}

#[cfg(not(windows))]
pub fn show_dock_native_menu(
    _hwnd_raw: isize,
    _state: &DockMenuState,
    _appearance: AppearanceConfig,
) -> Result<Option<DockMenuAction>, String> {
    Ok(None)
}

#[cfg(windows)]
pub use asrbox_platform_windows::{DockDropZone, FolderPopupOutcome};

#[cfg(not(windows))]
#[derive(Debug, Clone, Copy)]
pub struct DockDropZone {
    pub dock_id: u64,
    pub rect: PixelRect,
    pub lock_items: bool,
}

#[cfg(not(windows))]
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

#[cfg(windows)]
pub fn show_folder_native_popup(
    folder_path: &Path,
    title: Option<&str>,
    appearance: AppearanceConfig,
    source_dock_id: u64,
    dock_zones: &[DockDropZone],
) -> Result<FolderPopupOutcome, String> {
    asrbox_platform_windows::show_folder_native_popup(
        folder_path,
        title,
        appearance,
        source_dock_id,
        dock_zones,
    )
}

#[cfg(not(windows))]
pub fn show_folder_native_popup(
    _folder_path: &Path,
    _title: Option<&str>,
    _appearance: AppearanceConfig,
    _source_dock_id: u64,
    _dock_zones: &[DockDropZone],
) -> Result<FolderPopupOutcome, String> {
    Ok(FolderPopupOutcome::None)
}

#[cfg(windows)]
pub fn show_native_fluent_menu(
    hwnd_raw: isize,
    spec: &FluentMenuSpec,
    appearance: AppearanceConfig,
) -> Result<Option<u32>, String> {
    asrbox_platform_windows::show_native_fluent_menu(hwnd_raw, spec, appearance)
}

#[cfg(not(windows))]
pub fn show_native_fluent_menu(
    _hwnd_raw: isize,
    _spec: &FluentMenuSpec,
    _appearance: AppearanceConfig,
) -> Result<Option<u32>, String> {
    Ok(None)
}

#[cfg(windows)]
pub fn show_dock_tooltip(
    text: &str,
    anchor: PixelRect,
    edge_code: u8,
    appearance: AppearanceConfig,
) {
    asrbox_platform_windows::show_dock_tooltip(text, anchor, edge_code, appearance);
}

#[cfg(not(windows))]
pub fn show_dock_tooltip(
    _text: &str,
    _anchor: PixelRect,
    _edge_code: u8,
    _appearance: AppearanceConfig,
) {
}

#[cfg(windows)]
pub fn hide_dock_tooltip() {
    asrbox_platform_windows::hide_dock_tooltip();
}

#[cfg(not(windows))]
pub fn hide_dock_tooltip() {}

#[cfg(windows)]
pub fn resolve_simple_lnk_exe(path: &Path) -> Option<PathBuf> {
    asrbox_platform_windows::resolve_simple_lnk_exe(path)
}

#[cfg(not(windows))]
pub fn resolve_simple_lnk_exe(_path: &Path) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub fn cursor_screen_pos() -> PixelPoint {
    asrbox_platform_windows::cursor_screen_pos()
}

#[cfg(not(windows))]
pub fn cursor_screen_pos() -> PixelPoint {
    PixelPoint { x: 0, y: 0 }
}

#[cfg(windows)]
pub fn pick_multi_files() -> Result<Vec<PathBuf>, String> {
    asrbox_platform_windows::pick_multi_files()
}

#[cfg(not(windows))]
pub fn pick_multi_files() -> Result<Vec<PathBuf>, String> {
    Ok(Vec::new())
}

#[cfg(windows)]
pub fn import_path_into_dock_folder(src: &Path, folder_dir: &Path) -> Result<PathBuf, String> {
    asrbox_platform_windows::import_path_into_dock_folder(src, folder_dir)
}

#[cfg(not(windows))]
pub fn import_path_into_dock_folder(_src: &Path, _folder_dir: &Path) -> Result<PathBuf, String> {
    Err("dock folder import unavailable on non-Windows".to_owned())
}

#[cfg(windows)]
pub fn import_path_into_dock_folder_named(
    src: &Path,
    folder_dir: &Path,
    preferred_name: Option<&str>,
) -> Result<PathBuf, String> {
    asrbox_platform_windows::import_path_into_dock_folder_named(src, folder_dir, preferred_name)
}

#[cfg(not(windows))]
pub fn import_path_into_dock_folder_named(
    _src: &Path,
    _folder_dir: &Path,
    _preferred_name: Option<&str>,
) -> Result<PathBuf, String> {
    Err("dock folder import unavailable on non-Windows".to_owned())
}
