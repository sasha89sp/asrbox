use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use asrbox_core::{decode_supervisor_cmd, SupervisorCmd, WorkerMsg};
use asrbox_mod_about::AppPaths;
use asrbox_mod_dock::{
    cleanup_unused_folders, cleanup_unused_shortcuts, create_dock_folder, default_label_for_path,
    folders_dir_for_config, import_shortcut_dir, is_inside_dir, is_shortcut_only_dir,
    load_docks_from_file, localize_existing_docks, localize_shortcut_path,
    normalize_docks_portable_paths, portable_base_dir, save_docks_to_file,
    shortcuts_dir_for_config, to_portable_path, DockConfig, DockId, DockItem, DockLabelMode,
};
use asrbox_platform_api::{
    load_appearance_config, load_menu_config, AppearanceConfig, DockMenuAction, DockMenuVisibility,
    PixelPoint, PixelRect,
};
use slint::{ComponentHandle, SharedString, Timer, TimerMode};

use crate::dock_drag::{
    apply_item_drop, compute_dock_insert_index, dock_screen_rect, find_drop_target,
    find_external_drop_target, DockItemDragState, DockWindowBounds, DropOutcome, DropTarget,
    ExternalDropTarget,
};
use crate::dock_icons::{is_folder_target, resolve_dock_target, DockIconCache};
use crate::dock_view::{
    add_dock_config, apply_native_dock_action, build_dock_menu_state, compute_dock_item_anchor,
    compute_dock_rect, edge_to_code, remove_dock_config, set_custom_icon_config, sync_dock_window,
    toggle_dock_config,
};
use crate::generated::ui::{DockRenameDialog, DockWindow};
use crate::settings_state::apply_theme_to_window;
use crate::vibrancy::{
    apply_acrylic_vibrancy, apply_window_opacity, configure_desktop_window, configure_popup_window,
    enforce_skip_taskbar, install_dock_window_hooks, select_winit_backend, set_window_bounds,
    set_window_layer, set_window_visible, start_window_drag, window_hwnd_raw, window_outer_pos,
    winit_scale_factor, DesktopWindowSpec,
};
use crate::win_os::{
    activate_or_launch, cursor_screen_pos, emit_config_changed, emit_open_settings,
    emit_worker_log, emit_worker_msg, hide_dock_tooltip, import_path_into_dock_folder,
    import_path_into_dock_folder_named, is_parent_alive, open_item_location, open_text_file,
    pick_icon_file, pick_multi_files, primary_work_area, resolve_simple_lnk_exe, running_exe_paths,
    show_dock_native_menu, show_dock_tooltip, show_folder_native_popup, virtual_screen_rect,
    DockDropZone, FolderPopupOutcome,
};

struct DockHostState {
    paths: AppPaths,
    app_version: String,
    safe_mode: bool,
    appearance: AppearanceConfig,
    dark: bool,
    vis: DockMenuVisibility,
    configs: Vec<DockConfig>,
    windows: HashMap<DockId, DockWindow>,
    rename_dialog: Option<DockRenameDialog>,
    icons: DockIconCache,
    running_exes: HashSet<String>,
    drag_active_until: HashMap<DockId, Instant>,
    item_drag: Option<DockItemDragState>,
}

impl DockHostState {
    fn persist(&self) {
        let _ = save_docks_to_file(&self.paths.docks_cfg, &self.configs, &self.app_version);
    }

    fn shortcuts_dir(&self) -> PathBuf {
        shortcuts_dir_for_config(&self.paths.docks_cfg)
    }

    fn folders_dir(&self) -> PathBuf {
        folders_dir_for_config(&self.paths.docks_cfg)
    }
}

thread_local! {
    static DOCK_HOST: RefCell<Option<DockHostState>> = const { RefCell::new(None) };
    static FEEDBACK_TIP_GEN: Cell<u64> = const { Cell::new(0) };
}

fn bump_feedback_tip_gen() -> u64 {
    FEEDBACK_TIP_GEN.with(|cell| {
        let next = cell.get().wrapping_add(1);
        cell.set(next);
        next
    })
}

fn show_brief_dock_feedback(text: &str, pt: PixelPoint, appearance: AppearanceConfig) {
    let gen_id = bump_feedback_tip_gen();
    let anchor = PixelRect {
        x: pt.x.saturating_sub(16),
        y: pt.y.saturating_sub(24),
        width: 32,
        height: 32,
    };
    show_dock_tooltip(text, anchor, 3, appearance);
    Timer::single_shot(Duration::from_millis(1600), move || {
        let still_same = FEEDBACK_TIP_GEN.with(|c| c.get() == gen_id);
        let dragging = DOCK_HOST.with(|slot| {
            slot.borrow()
                .as_ref()
                .and_then(|s| s.item_drag.as_ref())
                .is_some_and(|d| d.active)
        });
        if still_same && !dragging {
            hide_dock_tooltip();
        }
    });
}

fn is_dock_item_folder(item: &DockItem, base_dir: &Path, folders_dir: &Path) -> bool {
    if item.is_separator() {
        return false;
    }
    let resolved = resolve_dock_target(&item.target, base_dir);
    is_folder_target(&resolved) && is_inside_dir(&resolved, folders_dir)
}

pub fn run_dock_host(
    paths: AppPaths,
    app_version: &str,
    parent_pid: u32,
    safe_mode: bool,
) -> Result<(), String> {
    select_winit_backend()?;
    emit_worker_msg(&WorkerMsg::Ready {
        module: "dock".to_owned(),
        pid: std::process::id(),
    });
    let appearance = load_appearance_config(&paths.appearance_cfg);
    let vis = load_menu_config(&paths.menus_cfg).dock;
    let mut configs = load_docks_from_file(&paths.docks_cfg).unwrap_or_default();
    if configs.is_empty() {
        configs.push(DockConfig::new(1, "Док 1"));
    }
    let sc_dir = shortcuts_dir_for_config(&paths.docks_cfg);
    let base_dir = portable_base_dir(&paths.docks_cfg);
    let normalized = normalize_docks_portable_paths(&mut configs, &paths.docks_cfg);
    let localized = localize_docks_smart(&mut configs, &sc_dir, &base_dir);
    if normalized || localized {
        let _ = save_docks_to_file(&paths.docks_cfg, &configs, app_version);
        cleanup_unused_shortcuts(&configs, &sc_dir);
    }
    let mut icons = DockIconCache::new(base_dir);
    let basenames = collect_tracked_exe_basenames(&configs, &mut icons);
    let running_exes = running_exe_paths(&basenames);
    let state = DockHostState {
        paths,
        app_version: app_version.to_owned(),
        safe_mode,
        appearance,
        dark: true,
        vis,
        configs,
        windows: HashMap::new(),
        rename_dialog: None,
        icons,
        running_exes,
        drag_active_until: HashMap::new(),
        item_drag: None,
    };
    DOCK_HOST.with(|slot| *slot.borrow_mut() = Some(state));
    // Create docks inside the running event loop so winit HWNDs exist immediately.
    Timer::single_shot(Duration::from_millis(1), sync_all_docks);
    emit_worker_log("INFO", "dock", "Slint-воркер док-панелей запущен");
    spawn_stdin_listener();
    let poll = Timer::default();
    poll.start(
        TimerMode::Repeated,
        Duration::from_millis(2500),
        refresh_running_dots,
    );
    let wd = Timer::default();
    if parent_pid > 0 {
        wd.start(TimerMode::Repeated, Duration::from_secs(2), move || {
            if !is_parent_alive(parent_pid) {
                shutdown_dock_host();
            }
        });
    }
    let res = slint::run_event_loop_until_quit().map_err(|e| format!("dock event loop: {e}"));
    DOCK_HOST.with(|slot| *slot.borrow_mut() = None);
    res
}

fn spawn_stdin_listener() {
    thread::spawn(|| {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if let Some(cmd) = decode_supervisor_cmd(&line) {
                let _ = slint::invoke_from_event_loop(move || handle_supervisor_cmd(cmd));
            }
        }
        let _ = slint::invoke_from_event_loop(shutdown_dock_host);
    });
}

fn reload_docks_from_disk() {
    DOCK_HOST.with(|slot| {
        if let Some(s) = slot.borrow_mut().as_mut() {
            s.appearance = load_appearance_config(&s.paths.appearance_cfg);
            s.vis = load_menu_config(&s.paths.menus_cfg).dock;
            if let Ok(mut fresh) = load_docks_from_file(&s.paths.docks_cfg) {
                if !fresh.is_empty() {
                    let sc_dir = s.shortcuts_dir();
                    let base_dir = s.icons.base_dir().to_path_buf();
                    let normalized = normalize_docks_portable_paths(&mut fresh, &s.paths.docks_cfg);
                    let localized = localize_docks_smart(&mut fresh, &sc_dir, &base_dir);
                    s.configs = fresh;
                    if normalized || localized {
                        s.persist();
                        cleanup_unused_shortcuts(&s.configs, &sc_dir);
                    }
                }
            }
        }
    });
    sync_all_docks();
}

fn handle_supervisor_cmd(cmd: SupervisorCmd) {
    match cmd {
        SupervisorCmd::ReloadConfig => reload_docks_from_disk(),
        SupervisorCmd::AddDock => mutate_docks(|s| {
            add_dock_config(&mut s.configs);
            s.safe_mode = false;
            true
        }),
        SupervisorCmd::ToggleDock(id) => mutate_docks(|s| toggle_dock_config(&mut s.configs, id)),
        SupervisorCmd::RemoveDock(id) => mutate_docks(|s| {
            let ok = remove_dock_config(&mut s.configs, id);
            if ok {
                let sc_dir = s.shortcuts_dir();
                let f_dir = s.folders_dir();
                cleanup_unused_shortcuts(&s.configs, &sc_dir);
                cleanup_unused_folders(&s.configs, &f_dir);
            }
            ok
        }),
        SupervisorCmd::Shutdown => shutdown_dock_host(),
        _ => {}
    }
}

fn shutdown_dock_host() {
    hide_dock_tooltip();
    DOCK_HOST.with(|slot| {
        if let Some(s) = slot.borrow_mut().take() {
            s.persist();
        }
    });
    let _ = slint::quit_event_loop();
}

fn sync_all_docks() {
    DOCK_HOST.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(s) = guard.as_mut() else {
            return;
        };
        let work_area = primary_work_area();
        let virtual_rect = virtual_screen_rect();
        let can_remove = s.configs.len() > 1;
        let active_ids: HashSet<DockId> = s
            .configs
            .iter()
            .filter(|c| !s.safe_mode && c.enabled)
            .map(|c| c.id)
            .collect();
        s.windows.retain(|id, win| {
            let keep = active_ids.contains(id);
            if !keep {
                hide_dock_tooltip();
                set_window_visible(win.window(), false);
            }
            keep
        });
        let configs = s.configs.clone();
        for cfg in &configs {
            if !s.safe_mode && cfg.enabled {
                sync_single_dock(s, cfg, work_area, virtual_rect, can_remove);
            }
        }
    });
}

fn sync_single_dock(
    s: &mut DockHostState,
    cfg: &DockConfig,
    work_area: PixelRect,
    virtual_rect: PixelRect,
    can_remove: bool,
) {
    if let Some(win) = s.windows.get(&cfg.id) {
        let sf = winit_scale_factor(win.window());
        let (x, y, width, height) = compute_dock_rect(cfg, work_area, virtual_rect, sf);
        let dark = apply_theme_to_window(win, s.appearance);
        if dark != s.dark {
            s.dark = dark;
            apply_acrylic_vibrancy(win.window(), dark);
        }
        sync_dock_window(win, cfg, &s.running_exes, &mut s.icons, can_remove);
        set_window_layer(win.window(), cfg.layer);
        apply_window_opacity(win.window(), cfg.opacity_percent);
        set_window_bounds(win.window(), x, y, width, height);
        set_window_visible(win.window(), true);
    } else if let Ok(win) = DockWindow::new() {
        let dark = apply_theme_to_window(&win, s.appearance);
        s.dark = dark;
        sync_dock_window(&win, cfg, &s.running_exes, &mut s.icons, can_remove);
        wire_dock_window(&win, cfg.id);
        let _ = win.show();
        let sf = winit_scale_factor(win.window());
        let (x, y, width, height) = compute_dock_rect(cfg, work_area, virtual_rect, sf);
        configure_desktop_window(
            win.window(),
            DesktopWindowSpec {
                x,
                y,
                width,
                height,
                min_w: 64,
                min_h: 42,
                resizable: false,
                layer: cfg.layer,
                dark,
                opacity_percent: cfg.opacity_percent,
            },
        );
        let dock_id = cfg.id;
        for delay_ms in [80u64, 260u64] {
            let weak = win.as_weak();
            Timer::single_shot(Duration::from_millis(delay_ms), move || {
                reapply_live_dock_bounds(dock_id, &weak);
            });
        }
        s.windows.insert(cfg.id, win);
    }
}

fn reapply_live_dock_bounds(dock_id: DockId, weak: &slint::Weak<DockWindow>) {
    let Some(u) = weak.upgrade() else {
        return;
    };
    let live_cfg = DOCK_HOST.with(|slot| {
        let g = slot.borrow();
        let s = g.as_ref()?;
        if s.drag_active_until
            .get(&dock_id)
            .is_some_and(|until| Instant::now() <= *until)
        {
            return None;
        }
        s.configs.iter().find(|c| c.id == dock_id).cloned()
    });
    let Some(cfg) = live_cfg else {
        return;
    };
    let wa = primary_work_area();
    let vr = virtual_screen_rect();
    let sf = winit_scale_factor(u.window());
    let (nx, ny, nw, nh) = compute_dock_rect(&cfg, wa, vr, sf);
    set_window_layer(u.window(), cfg.layer);
    apply_window_opacity(u.window(), cfg.opacity_percent);
    enforce_skip_taskbar(u.window());
    set_window_bounds(u.window(), nx, ny, nw, nh);
}

fn wire_dock_window(win: &DockWindow, dock_id: DockId) {
    let w = win.as_weak();
    win.on_drag_window(move || {
        hide_dock_tooltip();
        let Some(u) = w.upgrade() else {
            return;
        };
        set_drag_active(dock_id, Duration::from_secs(60));
        start_window_drag(u.window());
        set_drag_active(dock_id, Duration::from_millis(350));
        if let Some((x, y)) = window_outer_pos(u.window()) {
            persist_dragged_pos(dock_id, x, y);
        }
    });
    win.on_open_settings(|| emit_open_settings("dock"));
    win.on_item_drag_start(move |item_id, is_sep| {
        handle_item_drag_start(dock_id, item_id as u64, is_sep);
    });
    win.on_item_drag_move(move |item_id| handle_item_drag_move(dock_id, item_id as u64));
    win.on_item_drag_end(move |item_id| handle_item_drag_end(dock_id, item_id as u64));
    win.on_item_drag_cancel(handle_item_drag_cancel);
    win.on_hover_item(move |item_id, label| handle_dock_hover(dock_id, item_id, label.as_str()));
    win.on_open_context_menu(move |item_id, is_sep| {
        handle_dock_context_menu(dock_id, item_id, is_sep);
    });
    install_dock_window_hooks(
        win.window(),
        move |x, y| handle_dock_moved(dock_id, x, y),
        move |path| handle_file_dropped(dock_id, path),
    );
}

fn handle_dock_hover(dock_id: DockId, item_id: i32, label: &str) {
    let dragging = DOCK_HOST.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|s| s.item_drag.as_ref())
            .is_some_and(|d| d.active)
    });
    if dragging {
        return;
    }
    if item_id < 0 || label.trim().is_empty() {
        hide_dock_tooltip();
        return;
    }
    let tip = DOCK_HOST.with(|slot| {
        let g = slot.borrow();
        let s = g.as_ref()?;
        let cfg = s.configs.iter().find(|c| c.id == dock_id)?;
        if cfg.label_mode != DockLabelMode::HoverTooltip {
            return None;
        }
        let win = s.windows.get(&dock_id)?;
        let (wx, wy) = window_outer_pos(win.window())?;
        let sf = winit_scale_factor(win.window());
        let anchor = compute_dock_item_anchor(cfg, item_id as u64, wx, wy, sf)?;
        Some((anchor, edge_to_code(cfg.edge), s.appearance))
    });
    if let Some((anchor, edge_code, appearance)) = tip {
        bump_feedback_tip_gen();
        show_dock_tooltip(label, anchor, edge_code, appearance);
    } else {
        hide_dock_tooltip();
    }
}

fn set_drag_active(dock_id: DockId, ttl: Duration) {
    DOCK_HOST.with(|slot| {
        if let Some(s) = slot.borrow_mut().as_mut() {
            s.drag_active_until.insert(dock_id, Instant::now() + ttl);
        }
    });
}

fn persist_dragged_pos(dock_id: DockId, x: i32, y: i32) {
    DOCK_HOST.with(|slot| {
        if let Some(s) = slot.borrow_mut().as_mut() {
            if let Some(cfg) = s.configs.iter_mut().find(|c| c.id == dock_id) {
                if !cfg.locked && cfg.free_pos != Some((x, y)) {
                    cfg.free_pos = Some((x, y));
                    s.persist();
                }
            }
        }
    });
}

fn handle_dock_moved(dock_id: DockId, x: i32, y: i32) {
    DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut() else {
            return;
        };
        let is_user_drag = s
            .drag_active_until
            .get(&dock_id)
            .is_some_and(|until| Instant::now() <= *until);
        if !is_user_drag {
            return;
        }
        if let Some(cfg) = s.configs.iter_mut().find(|c| c.id == dock_id) {
            if !cfg.locked && cfg.free_pos != Some((x, y)) {
                cfg.free_pos = Some((x, y));
                s.persist();
            }
        }
    });
}

fn mutate_docks(f: impl FnOnce(&mut DockHostState) -> bool) {
    let changed = DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut() else {
            return false;
        };
        let ok = f(s);
        if ok {
            s.persist();
        }
        ok
    });
    if changed {
        sync_all_docks();
        emit_config_changed("dock");
    }
}

fn localize_dock_path(path: &Path, sc_dir: &Path, base_dir: &Path) -> PathBuf {
    let resolved =
        resolve_simple_lnk_exe(path).unwrap_or_else(|| localize_shortcut_path(path, sc_dir));
    to_portable_path(&resolved, base_dir)
}

fn localize_docks_smart(configs: &mut [DockConfig], sc_dir: &Path, base_dir: &Path) -> bool {
    let mut changed = false;
    for cfg in configs.iter_mut() {
        for item in &mut cfg.items {
            if item.is_separator() || item.target.as_os_str().is_empty() {
                continue;
            }
            let resolved = resolve_dock_target(&item.target, base_dir);
            if let Some(exe) = resolve_simple_lnk_exe(&resolved) {
                if item.label.trim().is_empty() {
                    item.label = default_label_for_path(&resolved);
                }
                item.target = to_portable_path(&exe, base_dir);
                changed = true;
            }
        }
    }
    localize_existing_docks(configs, sc_dir) || changed
}

fn external_drop_target_at_cursor(
    s: &DockHostState,
    dock_id: DockId,
    cursor: PixelPoint,
) -> ExternalDropTarget {
    let Some(cfg) = s.configs.iter().find(|c| c.id == dock_id) else {
        return ExternalDropTarget::InsertAt { insert_index: 0 };
    };
    let Some(win) = s.windows.get(&dock_id) else {
        return ExternalDropTarget::InsertAt {
            insert_index: cfg.items.len(),
        };
    };
    let Some((wx, wy)) = window_outer_pos(win.window()) else {
        return ExternalDropTarget::InsertAt {
            insert_index: cfg.items.len(),
        };
    };
    let sf = winit_scale_factor(win.window());
    let base_dir = s.icons.base_dir();
    let f_dir = s.folders_dir();
    find_external_drop_target(cfg, wx, wy, sf, cursor, |it| {
        is_dock_item_folder(it, base_dir, &f_dir)
    })
}

fn handle_file_dropped(dock_id: DockId, path: PathBuf) {
    let cursor = cursor_screen_pos();
    let outcome = DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut() else {
            return (false, None);
        };
        let sc_dir = s.shortcuts_dir();
        let f_dir = s.folders_dir();
        let base_dir = s.icons.base_dir().to_path_buf();
        let appearance = s.appearance;
        let drop_target = external_drop_target_at_cursor(s, dock_id, cursor);
        let Some(cfg) = s.configs.iter_mut().find(|c| c.id == dock_id) else {
            return (false, None);
        };
        if cfg.lock_items {
            emit_worker_log(
                "INFO",
                "dock",
                "Защита значков активна: добавление заблокировано",
            );
            return (false, None);
        }
        match drop_target {
            ExternalDropTarget::IntoFolder { target_item_id } => {
                let fb = drop_external_into_folder(cfg, target_item_id, &path, &base_dir, &f_dir)
                    .map(|t| (t, appearance));
                (false, fb)
            }
            ExternalDropTarget::MergeToFolder { target_item_id } => {
                let Some(fb) =
                    merge_external_with_item(cfg, target_item_id, &path, &f_dir, &base_dir)
                else {
                    return (false, None);
                };
                s.persist();
                cleanup_unused_shortcuts(&s.configs, &sc_dir);
                cleanup_unused_folders(&s.configs, &f_dir);
                (true, Some((fb, appearance)))
            }
            ExternalDropTarget::InsertAt { insert_index } => {
                let orig_label = default_label_for_path(&path);
                let target = if is_shortcut_only_dir(&path) {
                    let imported = import_shortcut_dir(&path, &f_dir).unwrap_or(path);
                    to_portable_path(&imported, &base_dir)
                } else {
                    localize_dock_path(&path, &sc_dir, &base_dir)
                };
                let next_id = cfg.next_item_id();
                let inserted =
                    DockItem::from_dropped_path(next_id, target).is_ok_and(|mut item| {
                        item.label = orig_label;
                        let idx = insert_index.min(cfg.items.len());
                        cfg.items.insert(idx, item);
                        true
                    });
                if inserted {
                    s.persist();
                }
                (inserted, None)
            }
        }
    });
    let (changed, feedback) = outcome;
    if changed {
        sync_all_docks();
        emit_config_changed("dock");
    }
    if let Some((text, appearance)) = feedback {
        show_brief_dock_feedback(&text, cursor, appearance);
    }
}

fn drop_external_into_folder(
    cfg: &DockConfig,
    target_item_id: u64,
    dropped_path: &Path,
    base_dir: &Path,
    folders_dir: &Path,
) -> Option<String> {
    let it = cfg
        .items
        .iter()
        .find(|i| i.id == target_item_id && !i.is_separator())?;
    let folder_dir = resolve_dock_target(&it.target, base_dir);
    if !is_folder_target(&folder_dir) || !is_inside_dir(&folder_dir, folders_dir) {
        return None;
    }
    if let Err(err) = import_path_into_dock_folder(dropped_path, &folder_dir) {
        emit_worker_log("ERROR", "dock", format!("Добавление в папку: {err}"));
        return None;
    }
    let name = if it.label.trim().is_empty() {
        "папку"
    } else {
        it.label.as_str()
    };
    Some(format!("📁 Добавлено в «{name}»"))
}

fn merge_external_with_item(
    cfg: &mut DockConfig,
    target_item_id: u64,
    dropped_path: &Path,
    folders_dir: &Path,
    base_dir: &Path,
) -> Option<String> {
    let pos = cfg
        .items
        .iter()
        .position(|i| i.id == target_item_id && !i.is_separator())?;
    let existing_target = resolve_dock_target(&cfg.items[pos].target, base_dir);
    let existing_label = cfg.items[pos].label.clone();
    let (folder_label, folder_dir) = match create_dock_folder(folders_dir) {
        Ok(pair) => pair,
        Err(err) => {
            emit_worker_log("ERROR", "dock", format!("Создание папки дока: {err}"));
            return None;
        }
    };
    let pref = (!existing_label.trim().is_empty()).then_some(existing_label.as_str());
    if let Err(err) = import_path_into_dock_folder_named(&existing_target, &folder_dir, pref) {
        emit_worker_log("ERROR", "dock", format!("Импорт ярлыка в папку: {err}"));
    }
    if let Err(err) = import_path_into_dock_folder(dropped_path, &folder_dir) {
        emit_worker_log("ERROR", "dock", format!("Импорт файла в папку: {err}"));
    }
    let portable_dir = to_portable_path(&folder_dir, base_dir);
    let new_id = cfg.next_item_id();
    let mut folder_item = DockItem::from_dropped_path(new_id, portable_dir).ok()?;
    folder_item.label = folder_label.clone();
    cfg.items[pos] = folder_item;
    Some(format!("📁 Создана папка «{folder_label}»"))
}

fn spawn_dock_launch(path: PathBuf, focus: bool) {
    thread::spawn(move || {
        if let Err(err) = activate_or_launch(&path, focus) {
            emit_worker_log("ERROR", "dock", format!("Запуск {}: {err}", path.display()));
        }
        let _ = slint::invoke_from_event_loop(|| {
            Timer::single_shot(Duration::from_millis(400), refresh_running_dots);
        });
    });
}

fn collect_dock_drop_zones(s: &DockHostState) -> Vec<DockDropZone> {
    s.windows
        .iter()
        .filter_map(|(&id, win)| {
            let cfg = s.configs.iter().find(|c| c.id == id && c.enabled)?;
            let (x, y) = window_outer_pos(win.window())?;
            let sf = winit_scale_factor(win.window()).max(1.0);
            Some(DockDropZone {
                dock_id: id,
                rect: dock_screen_rect(cfg, x, y, sf),
                lock_items: cfg.lock_items,
            })
        })
        .collect()
}

fn handle_launch_item(dock_id: DockId, item_id: u64) {
    hide_dock_tooltip();
    let info = DOCK_HOST.with(|slot| {
        let g = slot.borrow();
        let s = g.as_ref()?;
        let cfg = s.configs.iter().find(|c| c.id == dock_id)?;
        let it = cfg
            .items
            .iter()
            .find(|i| i.id == item_id && !i.is_separator())?;
        let path = resolve_dock_target(&it.target, s.icons.base_dir());
        let is_managed_folder = is_folder_target(&path) && is_inside_dir(&path, &s.folders_dir());
        let zones = if is_managed_folder {
            collect_dock_drop_zones(s)
        } else {
            Vec::new()
        };
        Some((
            path,
            it.label.clone(),
            is_managed_folder,
            cfg.focus_running_window,
            s.appearance,
            zones,
        ))
    });
    let Some((path, label, is_managed_folder, focus, appearance, zones)) = info else {
        return;
    };
    if is_managed_folder {
        // Defer modal Win32 folder popup out of Slint pointer-event(up) so focus settles cleanly.
        Timer::single_shot(Duration::from_millis(1), move || {
            let title = (!label.trim().is_empty()).then_some(label.as_str());
            let Ok(outcome) = show_folder_native_popup(&path, title, appearance, dock_id, &zones)
            else {
                return;
            };
            handle_folder_popup_outcome(dock_id, item_id, focus, appearance, outcome);
        });
        return;
    }
    spawn_dock_launch(path, focus);
}

fn handle_folder_popup_outcome(
    source_dock_id: DockId,
    folder_item_id: u64,
    focus: bool,
    appearance: AppearanceConfig,
    outcome: FolderPopupOutcome,
) {
    match outcome {
        FolderPopupOutcome::None => {}
        FolderPopupOutcome::Launch(chosen) => spawn_dock_launch(chosen, focus),
        FolderPopupOutcome::MoveToDock {
            entry_path,
            display_name,
            target_dock_id,
            drop_screen_pt,
        } => move_folder_entry_to_dock(
            source_dock_id,
            folder_item_id,
            target_dock_id,
            entry_path,
            display_name,
            drop_screen_pt,
        ),
        FolderPopupOutcome::RenameEntry {
            entry_path,
            display_name,
        } => open_folder_entry_rename_dialog(entry_path, display_name, appearance),
    }
}

fn compute_folder_move_insert_index(
    s: &DockHostState,
    source_dock_id: DockId,
    folder_item_id: u64,
    target_dock_id: DockId,
    drop_screen_pt: Option<PixelPoint>,
) -> Option<usize> {
    let cfg = s.configs.iter().find(|c| c.id == target_dock_id)?;
    if cfg.lock_items {
        return None;
    }
    if let Some(pt) = drop_screen_pt {
        return Some(
            s.windows
                .get(&target_dock_id)
                .and_then(|win| {
                    let (wx, wy) = window_outer_pos(win.window())?;
                    let sf = winit_scale_factor(win.window());
                    Some(compute_dock_insert_index(cfg, wx, wy, sf, pt))
                })
                .unwrap_or(cfg.items.len()),
        );
    }
    if target_dock_id == source_dock_id {
        let idx = cfg
            .items
            .iter()
            .position(|i| i.id == folder_item_id)
            .map_or(cfg.items.len(), |pos| pos + 1);
        return Some(idx);
    }
    Some(cfg.items.len())
}

fn move_folder_entry_to_dock(
    source_dock_id: DockId,
    folder_item_id: u64,
    target_dock_id: DockId,
    entry_path: PathBuf,
    display_name: String,
    drop_screen_pt: Option<PixelPoint>,
) {
    let cursor = drop_screen_pt.unwrap_or_else(cursor_screen_pos);
    let result = DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut() else {
            return (false, None);
        };
        let Some(insert_index) = compute_folder_move_insert_index(
            s,
            source_dock_id,
            folder_item_id,
            target_dock_id,
            drop_screen_pt,
        ) else {
            return (false, None);
        };
        let sc_dir = s.shortcuts_dir();
        let base_dir = s.icons.base_dir().to_path_buf();
        let appearance = s.appearance;
        let target = localize_dock_path(&entry_path, &sc_dir, &base_dir);
        let resolved_new = resolve_dock_target(&target, &base_dir);
        let Some(cfg) = s.configs.iter_mut().find(|c| c.id == target_dock_id) else {
            return (false, None);
        };
        let next_id = cfg.next_item_id();
        let Ok(mut item) = DockItem::from_dropped_path(next_id, target) else {
            return (false, None);
        };
        if !display_name.trim().is_empty() {
            item.label = display_name;
        }
        let idx = insert_index.min(cfg.items.len());
        cfg.items.insert(idx, item);
        if !same_path_icase(&resolved_new, &entry_path) {
            if entry_path.is_dir() {
                let _ = std::fs::remove_dir_all(&entry_path);
            } else {
                let _ = std::fs::remove_file(&entry_path);
            }
        }
        s.persist();
        (true, Some(appearance))
    });
    if let (true, Some(appearance)) = result {
        sync_all_docks();
        emit_config_changed("dock");
        show_brief_dock_feedback("↗ Вынесено на док", cursor, appearance);
    }
}

fn same_path_icase(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    !norm(a).is_empty() && norm(a) == norm(b)
}

fn handle_dock_context_menu(dock_id: DockId, item_id: i32, is_sep: bool) {
    hide_dock_tooltip();
    let hovered = (item_id >= 0).then_some(item_id as u64);
    let ctx = DOCK_HOST.with(|slot| {
        let g = slot.borrow();
        let s = g.as_ref()?;
        let cfg = s.configs.iter().find(|c| c.id == dock_id)?;
        let base_dir = s.icons.base_dir();
        let f_dir = s.folders_dir();
        let hovered_is_folder = hovered.is_some_and(|hid| {
            cfg.items
                .iter()
                .find(|i| i.id == hid && !i.is_separator())
                .is_some_and(|i| is_dock_item_folder(i, base_dir, &f_dir))
        });
        let hwnd = s
            .windows
            .get(&dock_id)
            .map_or(0, |w| window_hwnd_raw(w.window()));
        let menu_state = build_dock_menu_state(
            cfg,
            s.vis,
            hovered,
            is_sep,
            hovered_is_folder,
            s.configs.len() > 1,
        );
        Some((hwnd, menu_state, s.appearance, s.paths.docks_cfg.clone()))
    });
    let Some((hwnd, menu_state, appearance, docks_cfg)) = ctx else {
        return;
    };
    let Ok(Some(action)) = show_dock_native_menu(hwnd, &menu_state, appearance) else {
        return;
    };
    dispatch_dock_menu_action(dock_id, action, &docks_cfg);
}

fn dispatch_dock_menu_action(dock_id: DockId, action: DockMenuAction, docks_cfg: &Path) {
    match action {
        DockMenuAction::OpenSettings => emit_open_settings("dock"),
        DockMenuAction::OpenDockConfig => {
            let _ = open_text_file(docks_cfg);
        }
        DockMenuAction::ReloadDockConfig => reload_docks_from_disk(),
        DockMenuAction::AddNewDock => mutate_docks(|s| {
            add_dock_config(&mut s.configs);
            s.safe_mode = false;
            true
        }),
        DockMenuAction::AddFolder => add_folder_to_dock(dock_id),
        DockMenuAction::AddFilesToFolder(id) => add_files_to_dock_folder(dock_id, id),
        DockMenuAction::RemoveDock => mutate_docks(|s| {
            let ok = remove_dock_config(&mut s.configs, dock_id);
            if ok {
                let sc_dir = s.shortcuts_dir();
                let f_dir = s.folders_dir();
                cleanup_unused_shortcuts(&s.configs, &sc_dir);
                cleanup_unused_folders(&s.configs, &f_dir);
            }
            ok
        }),
        DockMenuAction::OpenItemFolder(id) => open_dock_item_folder(dock_id, id),
        DockMenuAction::RenameItem(id) => open_dock_item_rename_dialog(dock_id, id),
        DockMenuAction::ChooseItemIcon(id) => {
            if let Ok(Some(picked)) = pick_icon_file() {
                mutate_docks(|s| {
                    let base = s.icons.base_dir().to_path_buf();
                    let stored = to_portable_path(&picked, &base);
                    set_custom_icon_config(&mut s.configs, &mut s.icons, dock_id, id, stored)
                });
            }
        }
        other => {
            let is_remove = matches!(other, DockMenuAction::RemoveItem(_));
            mutate_docks(|s| {
                let icons = &mut s.icons;
                let ok = s
                    .configs
                    .iter_mut()
                    .find(|c| c.id == dock_id)
                    .is_some_and(|cfg| apply_native_dock_action(cfg, icons, other));
                if ok && is_remove {
                    let sc_dir = s.shortcuts_dir();
                    let f_dir = s.folders_dir();
                    cleanup_unused_shortcuts(&s.configs, &sc_dir);
                    cleanup_unused_folders(&s.configs, &f_dir);
                }
                ok
            });
        }
    }
}

fn add_folder_to_dock(dock_id: DockId) {
    mutate_docks(|s| {
        let f_dir = s.folders_dir();
        let base_dir = s.icons.base_dir().to_path_buf();
        let Some(cfg) = s.configs.iter_mut().find(|c| c.id == dock_id) else {
            return false;
        };
        if cfg.lock_items {
            return false;
        }
        let Ok((label, dir)) = create_dock_folder(&f_dir) else {
            emit_worker_log("ERROR", "dock", "Не удалось создать папку дока");
            return false;
        };
        let portable_dir = to_portable_path(&dir, &base_dir);
        let next_id = cfg.next_item_id();
        DockItem::from_dropped_path(next_id, portable_dir).is_ok_and(|mut item| {
            item.label = label;
            cfg.items.push(item);
            true
        })
    });
}

fn add_files_to_dock_folder(dock_id: DockId, item_id: u64) {
    let target = DOCK_HOST.with(|slot| {
        let g = slot.borrow();
        let s = g.as_ref()?;
        let cfg = s.configs.iter().find(|c| c.id == dock_id)?;
        let item = cfg
            .items
            .iter()
            .find(|i| i.id == item_id && !i.is_separator())?;
        let p = resolve_dock_target(&item.target, s.icons.base_dir());
        (is_folder_target(&p) && is_inside_dir(&p, &s.folders_dir())).then_some(p)
    });
    let Some(folder_dir) = target else {
        return;
    };
    let Ok(picked) = pick_multi_files() else {
        return;
    };
    for p in picked {
        if let Err(err) = import_path_into_dock_folder(&p, &folder_dir) {
            emit_worker_log("ERROR", "dock", format!("Добавление в папку: {err}"));
        }
    }
}

fn open_dock_item_folder(dock_id: DockId, item_id: u64) {
    let target = DOCK_HOST.with(|slot| {
        let g = slot.borrow();
        let s = g.as_ref()?;
        let cfg = s.configs.iter().find(|c| c.id == dock_id)?;
        let item = cfg.items.iter().find(|i| i.id == item_id)?;
        Some(resolve_dock_target(&item.target, s.icons.base_dir()))
    });
    if let Some(p) = target {
        thread::spawn(move || {
            let _ = open_item_location(&p);
        });
    }
}

fn collect_tracked_exe_basenames(
    configs: &[DockConfig],
    icons: &mut DockIconCache,
) -> HashSet<String> {
    let base_dir = icons.base_dir().to_path_buf();
    let mut names = HashSet::new();
    for cfg in configs {
        if !cfg.enabled || !cfg.show_running_indicator {
            continue;
        }
        for it in &cfg.items {
            if it.is_separator() {
                continue;
            }
            let resolved = resolve_dock_target(&it.target, &base_dir);
            if let Some(full) = icons.resolve_cached_exe_name(&resolved) {
                if let Some(base) = full.rsplit('\\').next().filter(|s| !s.is_empty()) {
                    names.insert(base.to_owned());
                }
            }
        }
    }
    names
}

fn refresh_running_dots() {
    let basenames = DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut() else {
            return HashSet::new();
        };
        collect_tracked_exe_basenames(&s.configs, &mut s.icons)
    });
    let fresh = running_exe_paths(&basenames);
    DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut().filter(|s| s.running_exes != fresh) else {
            return;
        };
        s.running_exes = fresh;
        let can_remove = s.configs.len() > 1;
        let configs = s.configs.clone();
        for cfg in &configs {
            if let Some(win) = s.windows.get(&cfg.id) {
                sync_dock_window(win, cfg, &s.running_exes, &mut s.icons, can_remove);
            }
        }
    });
}

fn collect_dock_bounds(s: &DockHostState) -> Vec<DockWindowBounds> {
    s.windows
        .iter()
        .filter_map(|(&id, win)| {
            let (x, y) = window_outer_pos(win.window())?;
            Some(DockWindowBounds {
                dock_id: id,
                x,
                y,
                scale_factor: winit_scale_factor(win.window()),
            })
        })
        .collect()
}

fn clear_drag_visuals(s: &DockHostState) {
    for win in s.windows.values() {
        win.set_dragging_item_id(-1);
        win.set_drop_indicator_index(-1);
        win.set_drop_target_item_id(-1);
    }
}

fn handle_item_drag_start(dock_id: DockId, item_id: u64, is_sep: bool) {
    let start_pt = cursor_screen_pos();
    DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut() else {
            return;
        };
        let Some(cfg) = s.configs.iter().find(|c| c.id == dock_id) else {
            return;
        };
        if cfg.lock_items {
            s.item_drag = None;
            return;
        }
        let Some(item) = cfg.items.iter().find(|i| i.id == item_id) else {
            return;
        };
        let is_folder = is_dock_item_folder(item, s.icons.base_dir(), &s.folders_dir());
        s.item_drag = Some(DockItemDragState::begin(
            dock_id,
            item_id,
            item.label.clone(),
            is_sep || item.is_separator(),
            is_folder,
            start_pt,
        ));
    });
}

fn find_item_label(configs: &[DockConfig], dock_id: DockId, item_id: u64) -> String {
    configs
        .iter()
        .find(|c| c.id == dock_id)
        .and_then(|c| c.items.iter().find(|i| i.id == item_id))
        .map(|i| i.label.trim().to_owned())
        .unwrap_or_default()
}

fn handle_item_drag_move(dock_id: DockId, item_id: u64) {
    let cursor = cursor_screen_pos();
    let tip: Option<(Option<String>, PixelPoint, AppearanceConfig)> = DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let s = g.as_mut()?;
        let drag_snapshot = {
            let drag = s.item_drag.as_ref()?;
            if drag.source_dock_id != dock_id || drag.item_id != item_id {
                return None;
            }
            if !drag.active && !drag.crossed_threshold(cursor) {
                return None;
            }
            drag.clone()
        };
        let bounds = collect_dock_bounds(s);
        let base_dir = s.icons.base_dir().to_path_buf();
        let f_dir = s.folders_dir();
        let target = find_drop_target(&s.configs, &bounds, &drag_snapshot, cursor, |it| {
            is_dock_item_folder(it, &base_dir, &f_dir)
        });
        let hint_text = match target {
            DropTarget::Dock { .. } => None,
            DropTarget::IntoFolder {
                dock_id: tid,
                target_item_id,
            } => {
                let lbl = find_item_label(&s.configs, tid, target_item_id);
                let name = if lbl.is_empty() { "папку" } else { &lbl };
                Some(format!("📁 Добавить в папку «{name}»"))
            }
            DropTarget::MergeToFolder {
                dock_id: tid,
                target_item_id,
            } => {
                let lbl = find_item_label(&s.configs, tid, target_item_id);
                let name = if lbl.is_empty() {
                    "ярлыком"
                } else {
                    &lbl
                };
                Some(format!("📁 Создать папку с «{name}»"))
            }
            DropTarget::LockedDock => Some("🔒 Значки на этой панели защищены".to_owned()),
            DropTarget::Delete => Some(drag_snapshot.delete_hint_text()),
        };
        if let Some(drag) = s.item_drag.as_mut() {
            drag.active = true;
        }
        for (&wid, win) in &s.windows {
            win.set_dragging_item_id(if wid == dock_id { item_id as i32 } else { -1 });
            let ind = match target {
                DropTarget::Dock {
                    dock_id: tid,
                    insert_index,
                } if tid == wid => insert_index as i32,
                _ => -1,
            };
            win.set_drop_indicator_index(ind);
            let highlight_id = match target {
                DropTarget::IntoFolder {
                    dock_id: tid,
                    target_item_id,
                }
                | DropTarget::MergeToFolder {
                    dock_id: tid,
                    target_item_id,
                } if tid == wid => target_item_id as i32,
                _ => -1,
            };
            win.set_drop_target_item_id(highlight_id);
        }
        Some((hint_text, cursor, s.appearance))
    });
    if let Some((hint_opt, pt, appearance)) = tip {
        if let Some(hint) = hint_opt {
            bump_feedback_tip_gen();
            let anchor = PixelRect {
                x: pt.x.saturating_sub(16),
                y: pt.y.saturating_sub(24),
                width: 32,
                height: 32,
            };
            show_dock_tooltip(&hint, anchor, 3, appearance);
        } else {
            hide_dock_tooltip();
        }
    }
}

fn handle_item_drag_end(dock_id: DockId, item_id: u64) {
    let cursor = cursor_screen_pos();
    hide_dock_tooltip();
    let result = DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut() else {
            return (false, false, None);
        };
        clear_drag_visuals(s);
        let Some(drag) = s.item_drag.take() else {
            return (false, true, None);
        };
        if !drag.active || drag.source_dock_id != dock_id || drag.item_id != item_id {
            return (false, !drag.is_separator, None);
        }
        let bounds = collect_dock_bounds(s);
        let base_dir = s.icons.base_dir().to_path_buf();
        let f_dir = s.folders_dir();
        let appearance = s.appearance;
        let target = find_drop_target(&s.configs, &bounds, &drag, cursor, |it| {
            is_dock_item_folder(it, &base_dir, &f_dir)
        });
        match target {
            DropTarget::IntoFolder {
                dock_id: dst_dock_id,
                target_item_id,
            } => {
                let Some(fb) =
                    apply_dock_drop_into_folder(s, dock_id, item_id, dst_dock_id, target_item_id)
                else {
                    return (false, false, None);
                };
                (true, false, Some((fb, appearance)))
            }
            DropTarget::MergeToFolder {
                dock_id: dst_dock_id,
                target_item_id,
            } => {
                let Some(fb) =
                    apply_dock_merge_to_folder(s, dock_id, item_id, dst_dock_id, target_item_id)
                else {
                    return (false, false, None);
                };
                (true, false, Some((fb, appearance)))
            }
            other => {
                let outcome = apply_item_drop(&mut s.configs, dock_id, item_id, other);
                if outcome == DropOutcome::NoOp {
                    return (false, false, None);
                }
                s.persist();
                if outcome == DropOutcome::Deleted {
                    let sc_dir = s.shortcuts_dir();
                    let f_dir = s.folders_dir();
                    cleanup_unused_shortcuts(&s.configs, &sc_dir);
                    cleanup_unused_folders(&s.configs, &f_dir);
                }
                (true, false, None)
            }
        }
    });
    let (changed, should_launch, feedback) = result;
    if changed {
        sync_all_docks();
        emit_config_changed("dock");
    } else if should_launch {
        handle_launch_item(dock_id, item_id);
    }
    if let Some((text, appearance)) = feedback {
        show_brief_dock_feedback(&text, cursor, appearance);
    }
}

fn apply_dock_drop_into_folder(
    s: &mut DockHostState,
    src_dock_id: DockId,
    src_item_id: u64,
    dst_dock_id: DockId,
    dst_item_id: u64,
) -> Option<String> {
    let base_dir = s.icons.base_dir().to_path_buf();
    let src_cfg = s.configs.iter().find(|c| c.id == src_dock_id)?;
    let dst_cfg = s.configs.iter().find(|c| c.id == dst_dock_id)?;
    if src_cfg.lock_items || dst_cfg.lock_items {
        return None;
    }
    let src_item = src_cfg
        .items
        .iter()
        .find(|i| i.id == src_item_id && !i.is_separator())?;
    let dst_item = dst_cfg
        .items
        .iter()
        .find(|i| i.id == dst_item_id && !i.is_separator())?;
    let src_resolved = resolve_dock_target(&src_item.target, &base_dir);
    let src_label = src_item.label.clone();
    let folder_dir = resolve_dock_target(&dst_item.target, &base_dir);
    let dst_label = dst_item.label.clone();
    if !is_folder_target(&folder_dir) || !is_inside_dir(&folder_dir, &s.folders_dir()) {
        return None;
    }
    let pref = (!src_label.trim().is_empty()).then_some(src_label.as_str());
    if let Err(err) = import_path_into_dock_folder_named(&src_resolved, &folder_dir, pref) {
        emit_worker_log("ERROR", "dock", format!("Перенос в папку: {err}"));
        return None;
    }
    if let Some(cfg) = s.configs.iter_mut().find(|c| c.id == src_dock_id) {
        cfg.items.retain(|i| i.id != src_item_id);
    }
    s.persist();
    let sc_dir = s.shortcuts_dir();
    let f_dir = s.folders_dir();
    cleanup_unused_shortcuts(&s.configs, &sc_dir);
    cleanup_unused_folders(&s.configs, &f_dir);
    let name = if dst_label.trim().is_empty() {
        "папку"
    } else {
        dst_label.as_str()
    };
    Some(format!("📁 Добавлено в «{name}»"))
}

fn apply_dock_merge_to_folder(
    s: &mut DockHostState,
    src_dock_id: DockId,
    src_item_id: u64,
    dst_dock_id: DockId,
    dst_item_id: u64,
) -> Option<String> {
    if src_dock_id == dst_dock_id && src_item_id == dst_item_id {
        return None;
    }
    let base_dir = s.icons.base_dir().to_path_buf();
    let f_dir = s.folders_dir();
    let sc_dir = s.shortcuts_dir();
    let (src_resolved, src_label, dst_resolved, dst_label) = {
        let src_cfg = s.configs.iter().find(|c| c.id == src_dock_id)?;
        let dst_cfg = s.configs.iter().find(|c| c.id == dst_dock_id)?;
        if src_cfg.lock_items || dst_cfg.lock_items {
            return None;
        }
        let src_it = src_cfg
            .items
            .iter()
            .find(|i| i.id == src_item_id && !i.is_separator())?;
        let dst_it = dst_cfg
            .items
            .iter()
            .find(|i| i.id == dst_item_id && !i.is_separator())?;
        (
            resolve_dock_target(&src_it.target, &base_dir),
            src_it.label.clone(),
            resolve_dock_target(&dst_it.target, &base_dir),
            dst_it.label.clone(),
        )
    };
    let (folder_label, folder_dir) = match create_dock_folder(&f_dir) {
        Ok(pair) => pair,
        Err(err) => {
            emit_worker_log("ERROR", "dock", format!("Создание папки дока: {err}"));
            return None;
        }
    };
    let dst_pref = (!dst_label.trim().is_empty()).then_some(dst_label.as_str());
    if let Err(err) = import_path_into_dock_folder_named(&dst_resolved, &folder_dir, dst_pref) {
        emit_worker_log("ERROR", "dock", format!("Импорт ярлыка в папку: {err}"));
    }
    let src_pref = (!src_label.trim().is_empty()).then_some(src_label.as_str());
    if let Err(err) = import_path_into_dock_folder_named(&src_resolved, &folder_dir, src_pref) {
        emit_worker_log("ERROR", "dock", format!("Импорт ярлыка в папку: {err}"));
    }
    let portable_dir = to_portable_path(&folder_dir, &base_dir);
    let dst_cfg = s.configs.iter_mut().find(|c| c.id == dst_dock_id)?;
    let dst_pos = dst_cfg.items.iter().position(|i| i.id == dst_item_id)?;
    let new_id = dst_cfg.next_item_id();
    let mut folder_item = DockItem::from_dropped_path(new_id, portable_dir).ok()?;
    folder_item.label = folder_label.clone();
    dst_cfg.items[dst_pos] = folder_item;
    if let Some(src_cfg) = s.configs.iter_mut().find(|c| c.id == src_dock_id) {
        src_cfg.items.retain(|i| i.id != src_item_id);
    }
    s.persist();
    cleanup_unused_shortcuts(&s.configs, &sc_dir);
    cleanup_unused_folders(&s.configs, &f_dir);
    Some(format!("📁 Создана папка «{folder_label}»"))
}

fn handle_item_drag_cancel() {
    hide_dock_tooltip();
    DOCK_HOST.with(|slot| {
        if let Some(s) = slot.borrow_mut().as_mut() {
            s.item_drag = None;
            clear_drag_visuals(s);
        }
    });
}

fn open_dock_item_rename_dialog(dock_id: DockId, item_id: u64) {
    let info = DOCK_HOST.with(|slot| {
        let g = slot.borrow();
        let s = g.as_ref()?;
        let cfg = s.configs.iter().find(|c| c.id == dock_id)?;
        let item = cfg
            .items
            .iter()
            .find(|i| i.id == item_id && !i.is_separator())?;
        let resolved = resolve_dock_target(&item.target, s.icons.base_dir());
        let is_folder = is_folder_target(&resolved);
        Some((item.label.clone(), is_folder, s.appearance))
    });
    let Some((current_label, is_folder, appearance)) = info else {
        return;
    };
    let Ok(dlg) = DockRenameDialog::new() else {
        return;
    };
    let dark = apply_theme_to_window(&dlg, appearance);
    let title = if is_folder {
        "Переименовать папку"
    } else {
        "Переименовать ярлык"
    };
    dlg.set_dialog_title(SharedString::from(title));
    dlg.set_value(SharedString::from(current_label.as_str()));
    dlg.on_confirm(move |raw| {
        let next = raw.trim().to_owned();
        close_rename_dialog();
        if !next.is_empty() {
            mutate_docks(|s| {
                s.configs
                    .iter_mut()
                    .find(|c| c.id == dock_id)
                    .and_then(|c| c.items.iter_mut().find(|i| i.id == item_id))
                    .is_some_and(|it| {
                        it.label = next;
                        true
                    })
            });
        }
    });
    dlg.on_cancel(close_rename_dialog);
    show_rename_dialog(dlg, dark);
}

fn open_folder_entry_rename_dialog(
    entry_path: PathBuf,
    current_name: String,
    appearance: AppearanceConfig,
) {
    let Ok(dlg) = DockRenameDialog::new() else {
        return;
    };
    let dark = apply_theme_to_window(&dlg, appearance);
    let title = if entry_path.is_dir() {
        "Переименовать папку"
    } else {
        "Переименовать ярлык"
    };
    dlg.set_dialog_title(SharedString::from(title));
    dlg.set_value(SharedString::from(current_name.as_str()));
    dlg.on_confirm(move |raw| {
        let next = raw.trim().to_owned();
        close_rename_dialog();
        if next.is_empty() {
            return;
        }
        if let Err(err) = rename_folder_entry_on_disk(&entry_path, &next) {
            emit_worker_log("ERROR", "dock", format!("Переименование в папке: {err}"));
        }
    });
    dlg.on_cancel(close_rename_dialog);
    show_rename_dialog(dlg, dark);
}

fn rename_folder_entry_on_disk(path: &Path, new_label: &str) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Не определена родительская папка".to_owned())?;
    let stem = sanitize_entry_stem(new_label);
    let ext = if path.is_dir() {
        None
    } else {
        path.extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
    };
    for idx in 1u32..=999 {
        let base = if idx == 1 {
            stem.clone()
        } else {
            format!("{stem}-{idx}")
        };
        let file_name = match ext {
            Some(e) => format!("{base}.{e}"),
            None => base,
        };
        let candidate = parent.join(file_name);
        if candidate == path {
            return Ok(candidate);
        }
        if candidate.exists() && !same_path_icase(&candidate, path) {
            continue;
        }
        std::fs::rename(path, &candidate).map_err(|e| format!("rename: {e}"))?;
        return Ok(candidate);
    }
    Err("Достигнут лимит имён файла".to_owned())
}

fn sanitize_entry_stem(raw: &str) -> String {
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

fn show_rename_dialog(dlg: DockRenameDialog, dark: bool) {
    let _ = dlg.show();
    let wa = primary_work_area();
    let pt = cursor_screen_pos();
    let sf = winit_scale_factor(dlg.window()).max(1.0);
    let phys_w = (316.0 * sf).round() as i32;
    let phys_h = (122.0 * sf).round() as i32;
    let max_x = (wa.x + wa.width as i32 - phys_w - 8).max(wa.x + 8);
    let max_y = (wa.y + wa.height as i32 - phys_h - 8).max(wa.y + 8);
    let dx = (pt.x - phys_w / 2).clamp(wa.x + 8, max_x);
    let dy = (pt.y - phys_h - 12).clamp(wa.y + 8, max_y);
    configure_popup_window(dlg.window(), dx, dy, 316, 122, dark);
    DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut() else {
            return;
        };
        if let Some(prev) = s.rename_dialog.replace(dlg) {
            set_window_visible(prev.window(), false);
        }
    });
}

fn close_rename_dialog() {
    DOCK_HOST.with(|slot| {
        let mut g = slot.borrow_mut();
        let Some(s) = g.as_mut() else {
            return;
        };
        if let Some(dlg) = s.rename_dialog.take() {
            set_window_visible(dlg.window(), false);
        }
    });
}
