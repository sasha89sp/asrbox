use std::collections::HashSet;
use std::rc::Rc;

use asrbox_mod_dock::{DockAlignment, DockConfig, DockEdge, DockItem, DockLabelMode, IconSource};
use asrbox_platform_api::{
    DockMenuAction, DockMenuState, DockMenuVisibility, PixelRect, WidgetLayer,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::dock_icons::{is_folder_target, resolve_dock_target, DockIconCache};
use crate::generated::ui::{DockWindow, SlintDockIconRow};
use crate::win_os::layer_to_idx;

pub fn compute_dock_size(cfg: &DockConfig) -> (u32, u32) {
    let icon = u32::from(cfg.icon_size_px.clamp(24, 128));
    let frame2 = u32::from(cfg.icon_frame_px.min(24)) * 2;
    let pad = u32::from(cfg.padding_px.clamp(4, 48));
    let gap = u32::from(cfg.item_spacing_px.min(48));
    let lm = cfg.label_mode.to_index();
    let tile_span = icon + frame2;
    let (tile_w, tile_h) = match lm {
        2 => (tile_span.max(58), tile_span + 18),
        3 => (104, 30),
        _ => (tile_span, tile_span),
    };
    let settings_span = if lm == 3 { 30 } else { tile_span };
    let horiz = cfg.edge.is_horizontal();
    let mut main_len = pad * 2;
    let mut count = 0u32;
    if !cfg.locked {
        main_len += 16;
        count += 1;
    }
    for it in &cfg.items {
        main_len += if it.is_separator() {
            10
        } else if horiz {
            tile_w
        } else {
            tile_h
        };
        count += 1;
    }
    if cfg.show_settings_button {
        main_len += settings_span;
        count += 1;
    }
    if count > 1 {
        main_len += gap * (count - 1);
    }
    let main_total = main_len + 4;
    let cross_total = (if horiz { tile_h } else { tile_w }) + pad * 2 + 4;
    let min_cross = if lm == 3 { 42 } else { 56 };
    if horiz {
        (main_total.max(88), cross_total.max(min_cross))
    } else {
        (cross_total.max(min_cross), main_total.max(88))
    }
}

pub fn compute_dock_rect(
    cfg: &DockConfig,
    work_area: PixelRect,
    virtual_rect: PixelRect,
    scale_factor: f64,
) -> (i32, i32, u32, u32) {
    let (w, h) = compute_dock_size(cfg);
    let sf = scale_factor.max(1.0);
    let phys_w = (f64::from(w) * sf).round() as i32;
    let phys_h = (f64::from(h) * sf).round() as i32;
    if let Some((fx, fy)) = cfg.free_pos {
        let min_x = virtual_rect.x - phys_w + 32;
        let max_x = virtual_rect.x + virtual_rect.width as i32 - 32;
        let min_y = virtual_rect.y;
        let max_y = virtual_rect.y + virtual_rect.height as i32 - 32;
        return (fx.clamp(min_x, max_x), fy.clamp(min_y, max_y), w, h);
    }
    let margin = (f64::from(cfg.edge_margin_px) * sf).round() as i32;
    let offset = match cfg.alignment {
        DockAlignment::Center => 0,
        DockAlignment::Offset(o) => o,
    };
    let (x, y) = match cfg.edge {
        DockEdge::Bottom => (
            work_area.x + (work_area.width as i32 - phys_w) / 2 + offset,
            work_area.y + work_area.height as i32 - phys_h - margin,
        ),
        DockEdge::Top => (
            work_area.x + (work_area.width as i32 - phys_w) / 2 + offset,
            work_area.y + margin,
        ),
        DockEdge::Left => (
            work_area.x + margin,
            work_area.y + (work_area.height as i32 - phys_h) / 2 + offset,
        ),
        DockEdge::Right => (
            work_area.x + work_area.width as i32 - phys_w - margin,
            work_area.y + (work_area.height as i32 - phys_h) / 2 + offset,
        ),
    };
    (x, y, w, h)
}

pub fn sync_dock_window(
    ui: &DockWindow,
    cfg: &DockConfig,
    running_exes: &HashSet<String>,
    icons: &mut DockIconCache,
    can_remove: bool,
) {
    let (dock_w, dock_h) = compute_dock_size(cfg);
    ui.set_dock_width(dock_w as f32);
    ui.set_dock_height(dock_h as f32);
    ui.window()
        .set_size(slint::LogicalSize::new(dock_w as f32, dock_h as f32));
    ui.set_dock_name(SharedString::from(cfg.name.as_str()));
    ui.set_is_horizontal(cfg.edge.is_horizontal());
    ui.set_icon_size(f32::from(cfg.icon_size_px.clamp(24, 128)));
    ui.set_icon_frame_px(f32::from(cfg.icon_frame_px.min(24)));
    ui.set_item_spacing(f32::from(cfg.item_spacing_px.min(48)));
    ui.set_dock_padding(f32::from(cfg.padding_px.clamp(4, 48)));
    ui.set_corner_radius(f32::from(cfg.corner_radius_px.clamp(4, 32)));
    ui.set_opacity_pct(i32::from(cfg.opacity_percent));
    ui.set_edge_index(i32::from(edge_to_code(cfg.edge)));
    ui.set_layer_index(layer_to_idx(cfg.layer));
    ui.set_label_mode(i32::from(cfg.label_mode.to_index()));
    ui.set_locked(cfg.locked);
    ui.set_lock_items(cfg.lock_items);
    ui.set_hover_zoom(cfg.hover_zoom.enabled);
    ui.set_show_running_dot(cfg.show_running_indicator);
    ui.set_focus_running(cfg.focus_running_window);
    ui.set_launch_anim(cfg.launch_animation_enabled);
    ui.set_show_settings_button(cfg.show_settings_button);
    ui.set_can_remove_dock(can_remove);
    let rows = build_dock_icon_rows(cfg, running_exes, icons);
    ui.set_items(ModelRc::from(Rc::new(VecModel::from(rows))));
}

pub fn edge_to_code(edge: DockEdge) -> u8 {
    match edge {
        DockEdge::Left => 0,
        DockEdge::Right => 1,
        DockEdge::Top => 2,
        DockEdge::Bottom => 3,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockItemSlotRect {
    pub item_id: u64,
    pub is_separator: bool,
    pub index: usize,
    pub rect: PixelRect,
}

pub fn compute_dock_item_slots(
    cfg: &DockConfig,
    win_x: i32,
    win_y: i32,
    scale_factor: f64,
) -> Vec<DockItemSlotRect> {
    let icon = u32::from(cfg.icon_size_px.clamp(24, 128));
    let frame2 = u32::from(cfg.icon_frame_px.min(24)) * 2;
    let pad = u32::from(cfg.padding_px.clamp(4, 48));
    let gap = u32::from(cfg.item_spacing_px.min(48));
    let lm = cfg.label_mode.to_index();
    let tile_span = icon + frame2;
    let (tile_w, tile_h) = match lm {
        2 => (tile_span.max(58), tile_span + 18),
        3 => (104, 30),
        _ => (tile_span, tile_span),
    };
    let settings_span = if lm == 3 { 30 } else { tile_span };
    let horiz = cfg.edge.is_horizontal();
    let mut content_main = 0u32;
    let mut count = 0u32;
    if !cfg.locked {
        content_main += 16;
        count += 1;
    }
    for it in &cfg.items {
        content_main += item_main_len(it, horiz, tile_w, tile_h);
        count += 1;
    }
    if cfg.show_settings_button {
        content_main += settings_span;
        count += 1;
    }
    if count > 1 {
        content_main += gap * (count - 1);
    }
    let (dock_w, dock_h) = compute_dock_size(cfg);
    let win_main = if horiz { dock_w } else { dock_h };
    let inner = win_main.saturating_sub(pad * 2);
    let mut main_pos = f64::from(pad) + f64::from(inner.saturating_sub(content_main)) * 0.5;
    if !cfg.locked {
        main_pos += 16.0 + f64::from(gap);
    }
    let sf = scale_factor.max(1.0);
    let mut out = Vec::with_capacity(cfg.items.len());
    for (index, it) in cfg.items.iter().enumerate() {
        let len = item_main_len(it, horiz, tile_w, tile_h);
        let rect = if horiz {
            PixelRect {
                x: win_x + (main_pos * sf).round() as i32,
                y: win_y,
                width: (f64::from(len) * sf).round().max(10.0) as u32,
                height: (f64::from(dock_h) * sf).round().max(16.0) as u32,
            }
        } else {
            PixelRect {
                x: win_x,
                y: win_y + (main_pos * sf).round() as i32,
                width: (f64::from(dock_w) * sf).round().max(16.0) as u32,
                height: (f64::from(len) * sf).round().max(10.0) as u32,
            }
        };
        out.push(DockItemSlotRect {
            item_id: it.id,
            is_separator: it.is_separator(),
            index,
            rect,
        });
        main_pos += f64::from(len + gap);
    }
    out
}

fn item_main_len(it: &DockItem, horiz: bool, tile_w: u32, tile_h: u32) -> u32 {
    if it.is_separator() {
        10
    } else if horiz {
        tile_w
    } else {
        tile_h
    }
}

pub fn compute_dock_item_anchor(
    cfg: &DockConfig,
    item_id: u64,
    win_x: i32,
    win_y: i32,
    scale_factor: f64,
) -> Option<PixelRect> {
    compute_dock_item_slots(cfg, win_x, win_y, scale_factor)
        .into_iter()
        .find(|s| s.item_id == item_id && !s.is_separator)
        .map(|s| s.rect)
}

pub fn build_dock_menu_state(
    cfg: &DockConfig,
    vis: DockMenuVisibility,
    hovered_item_id: Option<u64>,
    hovered_is_separator: bool,
    hovered_is_folder: bool,
    can_remove_dock: bool,
) -> DockMenuState {
    DockMenuState {
        edge_code: edge_to_code(cfg.edge),
        layer: cfg.layer,
        label_mode_code: cfg.label_mode.to_index(),
        is_centered: cfg.free_pos.is_none() && matches!(cfg.alignment, DockAlignment::Center),
        icon_size_px: cfg.icon_size_px,
        opacity_percent: cfg.opacity_percent,
        locked: cfg.locked,
        lock_items: cfg.lock_items,
        hover_zoom_enabled: cfg.hover_zoom.enabled,
        show_running_indicator: cfg.show_running_indicator,
        focus_running_window: cfg.focus_running_window,
        launch_animation_enabled: cfg.launch_animation_enabled,
        hovered_item_id,
        hovered_is_separator,
        hovered_is_folder,
        show_settings_button: cfg.show_settings_button,
        can_remove_dock,
        menu_vis: vis,
    }
}

fn build_dock_icon_rows(
    cfg: &DockConfig,
    running_exes: &HashSet<String>,
    icons: &mut DockIconCache,
) -> Vec<SlintDockIconRow> {
    let base_dir = icons.base_dir().to_path_buf();
    cfg.items
        .iter()
        .map(|it| {
            let resolved = resolve_dock_target(&it.target, &base_dir);
            let img = icons.get_or_load(it);
            let is_running = !it.is_separator()
                && cfg.show_running_indicator
                && icons
                    .resolve_cached_exe_name(&resolved)
                    .is_some_and(|exe| running_exes.contains(&exe));
            SlintDockIconRow {
                id: it.id as i32,
                label: SharedString::from(it.label.as_str()),
                is_separator: it.is_separator(),
                is_folder: !it.is_separator() && is_folder_target(&resolved),
                is_running,
                has_icon: img.is_some(),
                icon_img: img.unwrap_or_default(),
            }
        })
        .collect()
}

pub fn apply_native_dock_action(
    cfg: &mut DockConfig,
    icons: &mut DockIconCache,
    action: DockMenuAction,
) -> bool {
    match action {
        DockMenuAction::SetEdgeLeft => set_edge(cfg, DockEdge::Left),
        DockMenuAction::SetEdgeRight => set_edge(cfg, DockEdge::Right),
        DockMenuAction::SetEdgeTop => set_edge(cfg, DockEdge::Top),
        DockMenuAction::SetEdgeBottom => set_edge(cfg, DockEdge::Bottom),
        DockMenuAction::AlignCenter => {
            cfg.free_pos = None;
            cfg.alignment = DockAlignment::Center;
            true
        }
        DockMenuAction::SetLayerWallpaper => set_layer(cfg, WidgetLayer::Wallpaper),
        DockMenuAction::SetLayerNormal => set_layer(cfg, WidgetLayer::Normal),
        DockMenuAction::SetLayerTopmost => set_layer(cfg, WidgetLayer::Topmost),
        DockMenuAction::SetLabelMode(idx) => {
            cfg.label_mode = DockLabelMode::from_index(idx);
            true
        }
        DockMenuAction::SetOpacity(pct) => {
            cfg.opacity_percent = pct.clamp(20, 100);
            true
        }
        DockMenuAction::IconSizeSmall => set_icon_size(cfg, 40),
        DockMenuAction::IconSizeMedium => set_icon_size(cfg, 48),
        DockMenuAction::IconSizeLarge => set_icon_size(cfg, 64),
        DockMenuAction::ToggleLock => {
            cfg.locked = !cfg.locked;
            true
        }
        DockMenuAction::ToggleLockItems => {
            cfg.lock_items = !cfg.lock_items;
            true
        }
        DockMenuAction::ToggleHoverZoom => {
            cfg.hover_zoom.enabled = !cfg.hover_zoom.enabled;
            true
        }
        DockMenuAction::ToggleRunningIndicator => {
            cfg.show_running_indicator = !cfg.show_running_indicator;
            true
        }
        DockMenuAction::ToggleFocusRunning => {
            cfg.focus_running_window = !cfg.focus_running_window;
            true
        }
        DockMenuAction::ToggleLaunchAnimation => {
            cfg.launch_animation_enabled = !cfg.launch_animation_enabled;
            true
        }
        DockMenuAction::ToggleSettingsButton => {
            cfg.show_settings_button = !cfg.show_settings_button;
            true
        }
        DockMenuAction::ResetItemIcon(id) => reset_item_icon(cfg, icons, id),
        DockMenuAction::RemoveItem(id) if !cfg.lock_items => {
            let prev = cfg.items.len();
            cfg.items.retain(|i| i.id != id);
            cfg.items.len() != prev
        }
        DockMenuAction::AddSeparator if !cfg.lock_items => {
            let nid = cfg.next_item_id();
            cfg.items.push(DockItem::separator(nid));
            true
        }
        _ => false,
    }
}

fn set_edge(cfg: &mut DockConfig, edge: DockEdge) -> bool {
    cfg.edge = edge;
    cfg.free_pos = None;
    true
}

fn set_layer(cfg: &mut DockConfig, layer: WidgetLayer) -> bool {
    cfg.layer = layer;
    true
}

fn set_icon_size(cfg: &mut DockConfig, px: u16) -> bool {
    cfg.icon_size_px = px;
    true
}

fn reset_item_icon(cfg: &mut DockConfig, icons: &mut DockIconCache, id: u64) -> bool {
    let Some(it) = cfg.items.iter_mut().find(|i| i.id == id) else {
        return false;
    };
    it.icon = IconSource::AutoShell;
    icons.invalidate_item(it);
    true
}

pub fn add_dock_config(configs: &mut Vec<DockConfig>) {
    let next_id = configs.iter().map(|c| c.id).max().unwrap_or(0) + 1;
    let mut cfg = DockConfig::new(next_id, format!("Док {next_id}"));
    cfg.edge = match next_id % 4 {
        0 => DockEdge::Right,
        2 => DockEdge::Top,
        3 => DockEdge::Left,
        _ => DockEdge::Bottom,
    };
    configs.push(cfg);
}

pub fn toggle_dock_config(configs: &mut [DockConfig], dock_id: u64) -> bool {
    configs
        .iter_mut()
        .find(|c| c.id == dock_id)
        .is_some_and(|cfg| {
            cfg.enabled = !cfg.enabled;
            true
        })
}

pub fn remove_dock_config(configs: &mut Vec<DockConfig>, dock_id: u64) -> bool {
    if configs.len() <= 1 {
        return false;
    }
    configs.retain(|c| c.id != dock_id);
    true
}

pub fn set_custom_icon_config(
    configs: &mut [DockConfig],
    icons: &mut DockIconCache,
    dock_id: u64,
    item_id: u64,
    picked: std::path::PathBuf,
) -> bool {
    let Some(it) = configs
        .iter_mut()
        .find(|c| c.id == dock_id)
        .and_then(|c| c.items.iter_mut().find(|i| i.id == item_id))
    else {
        return false;
    };
    it.icon = IconSource::CustomFile(picked);
    icons.invalidate_item(it);
    true
}
