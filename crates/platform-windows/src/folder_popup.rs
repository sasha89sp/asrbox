use std::cell::RefCell;
use std::ffi::{c_void, OsString};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use asrbox_platform_api::{
    AppearanceConfig, FluentPalette, IconProvider, IconRequest, PixelPoint, PixelRect,
};
use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ESCAPE, VK_LBUTTON,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, ShowWindow,
    TranslateMessage, MSG, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_DROPFILES, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::dock_folders::import_path_into_dock_folder;
use crate::dock_tooltip::{hide_dock_tooltip, show_dock_tooltip};
use crate::fluent_menu_hook::{
    force_foreground, is_fluent_menu_open, last_menu_dismiss_click, MenuOutsideHookGuard,
    WM_MENU_DISMISS,
};
use crate::fluent_menu_win::monitor_work_area_at;
use crate::folder_popup_actions::{
    find_dock_drop_zone, remove_folder_entry_on_disk, show_folder_entry_context_menu, DockDropZone,
    FolderEntryCmd, FolderPopupOutcome,
};
use crate::folder_popup_render::{
    clamp_popup_origin, compute_folder_popup_layout, render_folder_popup, FolderEntry,
    FolderPopupLayout,
};
use crate::icons::WindowsIconProvider;
use crate::present_layered_bgra;
use crate::shell::{open_item_location, pick_sync_files_dialog};
use crate::slint_host::cursor_screen_pos;
use crate::window::{lparam_point, WM_MOUSELEAVE};

const MAX_FOLDER_ENTRIES: usize = 24;
const DRAG_THRESHOLD_PX: i32 = 10;

#[derive(Clone, Copy)]
struct DragTileState {
    entry_index: usize,
    start_screen: PixelPoint,
    active: bool,
}

enum PopupLoopResult {
    Closed,
    Launch(PathBuf),
    AddFiles,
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

struct FolderPopupSession {
    hwnd: HWND,
    folder_path: PathBuf,
    anchor_rect: PixelRect,
    work_area: PixelRect,
    title: String,
    entries: Vec<FolderEntry>,
    layout: FolderPopupLayout,
    origin: PixelPoint,
    palette: FluentPalette,
    appearance: AppearanceConfig,
    dock_zones: Vec<DockDropZone>,
    can_move_source: bool,
    hovered_tile: Option<usize>,
    hovered_add: bool,
    hovered_explorer: bool,
    tracking_leave: bool,
    in_context_menu: bool,
    hook_guard: Option<MenuOutsideHookGuard>,
    pending_ctx_menu: Option<(PathBuf, String, PixelPoint)>,
    drag: Option<DragTileState>,
    outcome: PopupLoopResult,
    done: bool,
}

thread_local! {
    static FOLDER_SESSION: RefCell<Option<FolderPopupSession>> = const { RefCell::new(None) };
}

pub(crate) fn show_folder_popup_with_title(
    hinstance: HINSTANCE,
    folder_path: &Path,
    title_override: Option<&str>,
    anchor_rect: PixelRect,
    palette: FluentPalette,
) -> Result<Option<PathBuf>, String> {
    let appearance = AppearanceConfig::default();
    let res = show_folder_popup_interactive(
        hinstance,
        folder_path,
        title_override,
        anchor_rect,
        palette,
        appearance,
        0,
        &[],
    )?;
    Ok(match res {
        FolderPopupOutcome::Launch(p) => Some(p),
        _ => None,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn show_folder_popup_interactive(
    hinstance: HINSTANCE,
    folder_path: &Path,
    title_override: Option<&str>,
    anchor_rect: PixelRect,
    palette: FluentPalette,
    appearance: AppearanceConfig,
    source_dock_id: u64,
    dock_zones: &[DockDropZone],
) -> Result<FolderPopupOutcome, String> {
    let can_move_source = dock_zones
        .iter()
        .find(|z| z.dock_id == source_dock_id)
        .is_some_and(|z| !z.lock_items);
    loop {
        let step = run_folder_popup_once(
            hinstance,
            folder_path,
            title_override,
            anchor_rect,
            palette,
            appearance,
            source_dock_id,
            can_move_source,
            dock_zones,
        )?;
        match step {
            PopupLoopResult::Closed => return Ok(FolderPopupOutcome::None),
            PopupLoopResult::Launch(p) => return Ok(FolderPopupOutcome::Launch(p)),
            PopupLoopResult::MoveToDock {
                entry_path,
                display_name,
                target_dock_id,
                drop_screen_pt,
            } => {
                return Ok(FolderPopupOutcome::MoveToDock {
                    entry_path,
                    display_name,
                    target_dock_id,
                    drop_screen_pt,
                });
            }
            PopupLoopResult::RenameEntry {
                entry_path,
                display_name,
            } => {
                return Ok(FolderPopupOutcome::RenameEntry {
                    entry_path,
                    display_name,
                });
            }
            PopupLoopResult::AddFiles => {
                let picked = pick_sync_files_dialog(HWND::default()).unwrap_or_default();
                if picked.is_empty() {
                    return Ok(FolderPopupOutcome::None);
                }
                for p in picked {
                    let _ = import_path_into_dock_folder(&p, folder_path);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_folder_popup_once(
    hinstance: HINSTANCE,
    folder_path: &Path,
    title_override: Option<&str>,
    anchor_rect: PixelRect,
    palette: FluentPalette,
    appearance: AppearanceConfig,
    source_dock_id: u64,
    can_move_source: bool,
    dock_zones: &[DockDropZone],
) -> Result<PopupLoopResult, String> {
    if is_fluent_menu_open() {
        return Ok(PopupLoopResult::Closed);
    }
    // SAFETY: Releasing active mouse capture before running a modal folder popup.
    unsafe {
        let _ = ReleaseCapture();
    }
    let entries = load_folder_entries(folder_path);
    let title = resolve_popup_title(folder_path, title_override);
    let anchor_center = PixelPoint {
        x: anchor_rect.x + (anchor_rect.width as i32) / 2,
        y: anchor_rect.y + (anchor_rect.height as i32) / 2,
    };
    let work_area = monitor_work_area_at(anchor_center);
    let layout = compute_folder_popup_layout(&entries);
    let origin = clamp_popup_origin(anchor_rect, &layout, work_area);

    let ex_style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
    // SAFETY: Creating a layered popup window using registered class AsrboxFolderPopupWindow.
    let hwnd = unsafe {
        let h = CreateWindowExW(
            ex_style,
            w!("AsrboxFolderPopupWindow"),
            w!(""),
            WS_POPUP,
            origin.x,
            origin.y,
            layout.total_w as i32,
            layout.total_h as i32,
            None,
            None,
            Some(hinstance),
            None,
        )
        .map_err(|e| format!("CreateWindowExW(folder_popup) failed: {e}"))?;
        DragAcceptFiles(h, true);
        h
    };

    let frame = render_folder_popup(
        &title, &entries, &layout, &palette, None, None, false, false,
    )?;
    let win_rect = PixelRect {
        x: origin.x,
        y: origin.y,
        width: layout.total_w,
        height: layout.total_h,
    };
    present_layered_bgra(hwnd, win_rect, &frame)?;

    let panel_rect = panel_screen_rect(origin, &layout);
    let hook_guard = MenuOutsideHookGuard::install_drag_friendly(hwnd, panel_rect);

    let prev = FOLDER_SESSION.with(|cell| {
        cell.borrow_mut().replace(FolderPopupSession {
            hwnd,
            folder_path: folder_path.to_path_buf(),
            anchor_rect,
            work_area,
            title,
            entries,
            layout,
            origin,
            palette,
            appearance,
            dock_zones: dock_zones.to_vec(),
            can_move_source,
            hovered_tile: None,
            hovered_add: false,
            hovered_explorer: false,
            tracking_leave: false,
            in_context_menu: false,
            hook_guard: Some(hook_guard),
            pending_ctx_menu: None,
            drag: None,
            outcome: PopupLoopResult::Closed,
            done: false,
        })
    });
    if let Some(old) = prev {
        // SAFETY: Destroying stale popup window on UI thread.
        unsafe {
            let _ = DestroyWindow(old.hwnd);
        }
    }

    // SAFETY: Showing our layered folder popup and moving keyboard/mouse focus to it.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    force_foreground(hwnd);
    run_folder_modal_loop(hinstance, source_dock_id);
    hide_dock_tooltip();

    let session = FOLDER_SESSION.with(|cell| cell.borrow_mut().take());
    if let Some(mut s) = session {
        drop(s.hook_guard.take());
        // SAFETY: Releasing any mouse capture and destroying owned popup HWND.
        unsafe {
            let _ = ReleaseCapture();
            let _ = DestroyWindow(s.hwnd);
        }
        Ok(s.outcome)
    } else {
        Ok(PopupLoopResult::Closed)
    }
}

fn resolve_popup_title(folder_path: &Path, title_override: Option<&str>) -> String {
    title_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            folder_path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.trim().is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| folder_path.display().to_string())
        })
}

fn panel_screen_rect(origin: PixelPoint, layout: &FolderPopupLayout) -> PixelRect {
    PixelRect {
        x: origin.x + layout.panel_x,
        y: origin.y + layout.panel_y,
        width: layout.panel_w.max(0) as u32,
        height: layout.panel_h.max(0) as u32,
    }
}

fn load_folder_entries(folder_path: &Path) -> Vec<FolderEntry> {
    let Ok(rd) = std::fs::read_dir(folder_path) else {
        return Vec::new();
    };
    let mut raw: Vec<(bool, String, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(name_os) = path.file_name() else {
            continue;
        };
        let name = name_os.to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if name.starts_with('.') || lower == "desktop.ini" || lower == "thumbs.db" {
            continue;
        }
        let is_dir = path.is_dir();
        let display_name = if is_dir {
            name
        } else {
            strip_shortcut_suffix(&name)
        };
        raw.push((is_dir, display_name, path));
    }
    raw.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()))
    });
    raw.truncate(MAX_FOLDER_ENTRIES);

    let icons = WindowsIconProvider::new();
    raw.into_iter()
        .map(|(is_dir, name, path)| {
            let icon = icons
                .load_icon(&IconRequest::AutoShell(path.clone()), 64)
                .ok();
            FolderEntry {
                name,
                path,
                is_dir,
                icon,
            }
        })
        .collect()
}

fn run_folder_modal_loop(hinstance: HINSTANCE, source_dock_id: u64) {
    let mut msg = MSG::default();
    loop {
        let finished = FOLDER_SESSION.with(|c| {
            c.try_borrow()
                .map(|g| g.as_ref().is_none_or(|s| s.done))
                .unwrap_or(true)
        });
        if finished {
            break;
        }
        // SAFETY: Standard Win32 modal message dispatch while folder popup is open.
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0).0 };
        if status <= 0 {
            break;
        }
        // SAFETY: Translating and dispatching valid MSG.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        run_pending_context_menu(hinstance, source_dock_id);
    }
}

struct PendingCtxMenu {
    hwnd: HWND,
    panel_rect: PixelRect,
    entry_path: PathBuf,
    display_name: String,
    screen_pt: PixelPoint,
    can_move: bool,
    palette: FluentPalette,
}

fn run_pending_context_menu(hinstance: HINSTANCE, source_dock_id: u64) {
    let ctx = FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return None;
        };
        let s = guard.as_mut()?;
        let (entry_path, display_name, screen_pt) = s.pending_ctx_menu.take()?;
        s.in_context_menu = true;
        drop(s.hook_guard.take());
        Some(PendingCtxMenu {
            hwnd: s.hwnd,
            panel_rect: panel_screen_rect(s.origin, &s.layout),
            entry_path,
            display_name,
            screen_pt,
            can_move: s.can_move_source,
            palette: s.palette,
        })
    });
    let Some(ctx) = ctx else {
        return;
    };
    let hwnd = ctx.hwnd;
    let res = show_folder_entry_context_menu(hinstance, ctx.screen_pt, ctx.can_move, ctx.palette);
    let cmd = res.unwrap_or(FolderEntryCmd::None);
    let dismiss_click = last_menu_dismiss_click();
    let keep_open = FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return false;
        };
        let Some(s) = guard.as_mut() else {
            return false;
        };
        s.in_context_menu = false;
        apply_context_menu_cmd(s, source_dock_id, ctx, cmd, dismiss_click)
    });
    if keep_open {
        force_foreground(hwnd);
    }
}

fn apply_context_menu_cmd(
    s: &mut FolderPopupSession,
    source_dock_id: u64,
    ctx: PendingCtxMenu,
    cmd: FolderEntryCmd,
    dismiss_click: Option<PixelPoint>,
) -> bool {
    match cmd {
        FolderEntryCmd::None => {
            if dismiss_click.is_some_and(|pt| !rect_contains(ctx.panel_rect, pt)) {
                s.outcome = PopupLoopResult::Closed;
                s.done = true;
                return false;
            }
            let rect = panel_screen_rect(s.origin, &s.layout);
            s.hook_guard = Some(MenuOutsideHookGuard::install_drag_friendly(s.hwnd, rect));
            true
        }
        FolderEntryCmd::Open => {
            s.outcome = PopupLoopResult::Launch(ctx.entry_path);
            s.done = true;
            false
        }
        FolderEntryCmd::MoveToDock => {
            s.outcome = PopupLoopResult::MoveToDock {
                entry_path: ctx.entry_path,
                display_name: ctx.display_name,
                target_dock_id: source_dock_id,
                drop_screen_pt: None,
            };
            s.done = true;
            false
        }
        FolderEntryCmd::Rename => {
            s.outcome = PopupLoopResult::RenameEntry {
                entry_path: ctx.entry_path,
                display_name: ctx.display_name,
            };
            s.done = true;
            false
        }
        FolderEntryCmd::OpenLocation => {
            let _ = open_item_location(&ctx.entry_path);
            s.outcome = PopupLoopResult::Closed;
            s.done = true;
            false
        }
        FolderEntryCmd::Delete => {
            remove_folder_entry_on_disk(&ctx.entry_path);
            reload_popup_entries_in_place(s);
            let rect = panel_screen_rect(s.origin, &s.layout);
            s.hook_guard = Some(MenuOutsideHookGuard::install_drag_friendly(s.hwnd, rect));
            true
        }
    }
}

fn is_in_context_menu() -> bool {
    FOLDER_SESSION.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.in_context_menu))
            .unwrap_or(false)
    })
}

pub(crate) unsafe extern "system" fn folder_popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            on_mouse_move(hwnd, lparam_point(lparam));
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            on_mouse_leave();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            on_left_down(hwnd, lparam_point(lparam));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            on_left_up(lparam_point(lparam));
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let _ = cancel_active_drag();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            on_right_up(lparam_point(lparam));
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let _ = cancel_active_drag();
            LRESULT(0)
        }
        WM_DROPFILES => {
            on_drop_files(HDROP(wparam.0 as *mut c_void));
            LRESULT(0)
        }
        WM_CANCELMODE | WM_MENU_DISMISS => {
            if !is_in_context_menu() {
                close_popup(PopupLoopResult::Closed);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            if !cancel_active_drag() && !is_in_context_menu() {
                close_popup(PopupLoopResult::Closed);
            }
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            let other = HWND(wparam.0 as *mut c_void);
            if other != hwnd && !is_left_button_down() && !is_in_context_menu() {
                close_popup(PopupLoopResult::Closed);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let other = HWND(lparam.0 as *mut c_void);
                if other != hwnd && !is_left_button_down() && !is_in_context_menu() {
                    close_popup(PopupLoopResult::Closed);
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn is_left_button_down() -> bool {
    // SAFETY: Querying current async left mouse button state to allow Explorer drag-and-drop.
    unsafe { (GetAsyncKeyState(i32::from(VK_LBUTTON.0)) as u16 & 0x8000) != 0 }
}

fn strip_shortcut_suffix(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for ext in [".lnk", ".url"] {
        if lower.ends_with(ext) && name.len() > ext.len() {
            return name[..name.len() - ext.len()].to_owned();
        }
    }
    name.to_owned()
}

fn cancel_active_drag() -> bool {
    let canceled = FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return false;
        };
        let Some(s) = guard.as_mut() else {
            return false;
        };
        if s.drag.take().is_some() {
            repaint_popup(s);
            true
        } else {
            false
        }
    });
    if canceled {
        hide_dock_tooltip();
        // SAFETY: Releasing mouse capture after canceling tile drag.
        unsafe {
            let _ = ReleaseCapture();
        }
    }
    canceled
}

fn on_left_down(hwnd: HWND, pt: PixelPoint) {
    let screen_pt = cursor_screen_pos();
    let captured = FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return false;
        };
        let Some(s) = guard.as_mut() else {
            return false;
        };
        let tile = s
            .layout
            .tiles
            .iter()
            .find(|t| rect_contains(t.rect, pt))
            .map(|t| t.entry_index);
        if let Some(entry_index) = tile {
            s.drag = Some(DragTileState {
                entry_index,
                start_screen: screen_pt,
                active: false,
            });
            true
        } else {
            s.drag = None;
            false
        }
    });
    if captured {
        // SAFETY: Capturing mouse on active popup HWND so drag continues outside popup bounds.
        unsafe {
            let _ = SetCapture(hwnd);
        }
    }
}

fn on_left_up(pt: PixelPoint) {
    let screen_pt = cursor_screen_pos();
    // Take active drag BEFORE ReleaseCapture, because ReleaseCapture synchronously
    // dispatches WM_CAPTURECHANGED which cancels any drag still stored in session.
    let active_drag = FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return None;
        };
        let s = guard.as_mut()?;
        s.drag.take().filter(|d| d.active)
    });
    hide_dock_tooltip();
    // SAFETY: Releasing any mouse capture acquired in WM_LBUTTONDOWN.
    unsafe {
        let _ = ReleaseCapture();
    }
    let next_action = FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return None;
        };
        let s = guard.as_mut()?;
        if let Some(drag) = active_drag {
            return finish_tile_drag(s, drag, screen_pt);
        }
        if rect_contains(s.layout.add_btn, pt) {
            return Some(PopupLoopResult::AddFiles);
        }
        if rect_contains(s.layout.explorer_btn, pt) {
            return Some(PopupLoopResult::Launch(s.folder_path.clone()));
        }
        let chosen = s
            .layout
            .tiles
            .iter()
            .find(|t| rect_contains(t.rect, pt))
            .and_then(|t| s.entries.get(t.entry_index))
            .map(|e| e.path.clone());
        Some(chosen.map_or(PopupLoopResult::Closed, PopupLoopResult::Launch))
    });
    if let Some(res) = next_action {
        close_popup(res);
    }
}

fn finish_tile_drag(
    s: &mut FolderPopupSession,
    drag: DragTileState,
    screen_pt: PixelPoint,
) -> Option<PopupLoopResult> {
    let panel_rect = panel_screen_rect(s.origin, &s.layout);
    if rect_contains(panel_rect, screen_pt) {
        repaint_popup(s);
        return None;
    }
    let Some((entry_path, display_name)) = s
        .entries
        .get(drag.entry_index)
        .map(|e| (e.path.clone(), e.name.clone()))
    else {
        repaint_popup(s);
        return None;
    };
    if let Some(zone) = find_dock_drop_zone(&s.dock_zones, screen_pt) {
        if zone.lock_items {
            repaint_popup(s);
            return None;
        }
        return Some(PopupLoopResult::MoveToDock {
            entry_path,
            display_name,
            target_dock_id: zone.dock_id,
            drop_screen_pt: Some(screen_pt),
        });
    }
    remove_folder_entry_on_disk(&entry_path);
    reload_popup_entries_in_place(s);
    None
}

fn on_right_up(pt: PixelPoint) {
    let screen_pt = cursor_screen_pos();
    FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return;
        };
        let Some(s) = guard.as_mut() else {
            return;
        };
        if s.in_context_menu {
            return;
        }
        let hit = s
            .layout
            .tiles
            .iter()
            .find(|t| rect_contains(t.rect, pt))
            .and_then(|t| s.entries.get(t.entry_index).map(|e| (t.entry_index, e)));
        if let Some((idx, entry)) = hit {
            s.hovered_tile = Some(idx);
            s.pending_ctx_menu = Some((entry.path.clone(), entry.name.clone(), screen_pt));
            repaint_popup(s);
        }
    });
}

fn on_drop_files(hdrop: HDROP) {
    // SAFETY: `hdrop` is a valid Win32 HDROP handle from WM_DROPFILES; released by DragFinish.
    let dropped = unsafe {
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        let mut out = Vec::with_capacity(count as usize);
        for idx in 0..count {
            let len = DragQueryFileW(hdrop, idx, None);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let copied = DragQueryFileW(hdrop, idx, Some(&mut buf));
            if copied > 0 {
                let text = OsString::from_wide(&buf[..copied as usize]);
                out.push(PathBuf::from(text));
            }
        }
        DragFinish(hdrop);
        out
    };
    if dropped.is_empty() {
        return;
    }
    FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return;
        };
        let Some(s) = guard.as_mut() else {
            return;
        };
        for p in dropped {
            let _ = import_path_into_dock_folder(&p, &s.folder_path);
        }
        reload_popup_entries_in_place(s);
    });
}

fn reload_popup_entries_in_place(s: &mut FolderPopupSession) {
    s.entries = load_folder_entries(&s.folder_path);
    s.layout = compute_folder_popup_layout(&s.entries);
    s.origin = clamp_popup_origin(s.anchor_rect, &s.layout, s.work_area);
    s.hovered_tile = None;
    MenuOutsideHookGuard::update_rects(panel_screen_rect(s.origin, &s.layout), None);
    repaint_popup(s);
}

fn on_mouse_move(hwnd: HWND, pt: PixelPoint) {
    let screen_pt = cursor_screen_pos();
    let drag_tip: Option<(Option<String>, AppearanceConfig)> = FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return None;
        };
        let s = guard.as_mut()?;
        if let Some(drag) = s.drag {
            let dx = (screen_pt.x - drag.start_screen.x).abs();
            let dy = (screen_pt.y - drag.start_screen.y).abs();
            let now_active = drag.active || dx >= DRAG_THRESHOLD_PX || dy >= DRAG_THRESHOLD_PX;
            if !drag.active && now_active {
                if let Some(cur) = s.drag.as_mut() {
                    cur.active = true;
                }
                repaint_popup(s);
            }
            if now_active {
                let name = s
                    .entries
                    .get(drag.entry_index)
                    .map(|e| e.name.as_str())
                    .unwrap_or("элемент");
                let panel_rect = panel_screen_rect(s.origin, &s.layout);
                let hint = if rect_contains(panel_rect, screen_pt) {
                    None
                } else if let Some(zone) = find_dock_drop_zone(&s.dock_zones, screen_pt) {
                    if zone.lock_items {
                        Some("🔒 Значки на этой панели защищены".to_owned())
                    } else {
                        Some(format!("↗ Вынести «{name}» на док-панель"))
                    }
                } else {
                    Some(format!("✕ Отпустите, чтобы удалить «{name}»"))
                };
                return Some((hint, s.appearance));
            }
            return None;
        }
        if !s.tracking_leave {
            s.tracking_leave = true;
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: Valid TRACKMOUSEEVENT for our active popup HWND.
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
        }
        let next_add = rect_contains(s.layout.add_btn, pt);
        let next_exp = rect_contains(s.layout.explorer_btn, pt);
        let next_tile = s
            .layout
            .tiles
            .iter()
            .find(|t| rect_contains(t.rect, pt))
            .map(|t| t.entry_index);
        if s.hovered_add != next_add
            || s.hovered_explorer != next_exp
            || s.hovered_tile != next_tile
        {
            s.hovered_add = next_add;
            s.hovered_explorer = next_exp;
            s.hovered_tile = next_tile;
            repaint_popup(s);
        }
        None
    });
    if let Some((hint_opt, appearance)) = drag_tip {
        if let Some(hint) = hint_opt {
            let anchor = PixelRect {
                x: screen_pt.x.saturating_sub(16),
                y: screen_pt.y.saturating_sub(24),
                width: 32,
                height: 32,
            };
            show_dock_tooltip(&hint, anchor, 3, appearance);
        } else {
            hide_dock_tooltip();
        }
    }
}

fn on_mouse_leave() {
    FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return;
        };
        let Some(s) = guard.as_mut() else {
            return;
        };
        s.tracking_leave = false;
        if s.drag.is_some() {
            return;
        }
        if s.hovered_add || s.hovered_explorer || s.hovered_tile.is_some() {
            s.hovered_add = false;
            s.hovered_explorer = false;
            s.hovered_tile = None;
            repaint_popup(s);
        }
    });
}

fn repaint_popup(s: &FolderPopupSession) {
    let dragging_tile = s.drag.as_ref().filter(|d| d.active).map(|d| d.entry_index);
    if let Ok(frame) = render_folder_popup(
        &s.title,
        &s.entries,
        &s.layout,
        &s.palette,
        s.hovered_tile,
        dragging_tile,
        s.hovered_add,
        s.hovered_explorer,
    ) {
        let rect = PixelRect {
            x: s.origin.x,
            y: s.origin.y,
            width: s.layout.total_w,
            height: s.layout.total_h,
        };
        let _ = present_layered_bgra(s.hwnd, rect, &frame);
    }
}

fn close_popup(outcome: PopupLoopResult) {
    FOLDER_SESSION.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return;
        };
        if let Some(s) = guard.as_mut() {
            s.outcome = outcome;
            s.done = true;
        }
    });
}

fn rect_contains(r: PixelRect, pt: PixelPoint) -> bool {
    pt.x >= r.x && pt.y >= r.y && pt.x < r.x + r.width as i32 && pt.y < r.y + r.height as i32
}
