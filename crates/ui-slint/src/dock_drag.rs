use asrbox_mod_dock::{DockConfig, DockId};
use asrbox_platform_api::{PixelPoint, PixelRect};

use crate::dock_view::compute_dock_size;

pub const DRAG_THRESHOLD_PX: i32 = 6;
const DROP_MARGIN_LOGICAL: f64 = 36.0;

#[derive(Debug, Clone)]
pub struct DockItemDragState {
    pub source_dock_id: DockId,
    pub item_id: u64,
    pub item_label: String,
    pub is_separator: bool,
    pub start_screen: PixelPoint,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockWindowBounds {
    pub dock_id: DockId,
    pub x: i32,
    pub y: i32,
    pub scale_factor: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropTarget {
    Dock {
        dock_id: DockId,
        insert_index: usize,
    },
    LockedDock,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropOutcome {
    Reordered,
    Transferred,
    Deleted,
    NoOp,
}

impl DockItemDragState {
    pub fn begin(
        source_dock_id: DockId,
        item_id: u64,
        item_label: String,
        is_separator: bool,
        start_screen: PixelPoint,
    ) -> Self {
        Self {
            source_dock_id,
            item_id,
            item_label,
            is_separator,
            start_screen,
            active: false,
        }
    }

    pub fn crossed_threshold(&self, cursor: PixelPoint) -> bool {
        (cursor.x - self.start_screen.x).abs() >= DRAG_THRESHOLD_PX
            || (cursor.y - self.start_screen.y).abs() >= DRAG_THRESHOLD_PX
    }

    pub fn delete_hint_text(&self) -> String {
        if self.is_separator {
            "✕ Отпустите, чтобы удалить разделитель".to_owned()
        } else if self.item_label.trim().is_empty() {
            "✕ Отпустите, чтобы удалить".to_owned()
        } else {
            format!("✕ Отпустите, чтобы удалить «{}»", self.item_label)
        }
    }
}

pub fn find_drop_target(
    configs: &[DockConfig],
    bounds: &[DockWindowBounds],
    cursor: PixelPoint,
) -> DropTarget {
    let mut best: Option<(i32, DockId, usize, bool)> = None;
    for b in bounds {
        let Some(cfg) = configs.iter().find(|c| c.id == b.dock_id && c.enabled) else {
            continue;
        };
        let sf = b.scale_factor.max(1.0);
        let rect = dock_screen_rect(cfg, b.x, b.y, sf);
        let dist = rect_distance(rect, cursor);
        let margin = (DROP_MARGIN_LOGICAL * sf).round() as i32;
        if dist <= margin {
            let idx = compute_insert_index(cfg, b.x, b.y, sf, cursor);
            let better = match best {
                None => true,
                Some((best_d, _, _, _)) => dist < best_d,
            };
            if better {
                best = Some((dist, cfg.id, idx, cfg.lock_items));
            }
        }
    }
    match best {
        Some((_, _, _, true)) => DropTarget::LockedDock,
        Some((_, dock_id, insert_index, false)) => DropTarget::Dock {
            dock_id,
            insert_index,
        },
        None => DropTarget::Delete,
    }
}

pub fn apply_item_drop(
    configs: &mut [DockConfig],
    source_dock_id: DockId,
    item_id: u64,
    target: DropTarget,
) -> DropOutcome {
    match target {
        DropTarget::LockedDock => DropOutcome::NoOp,
        DropTarget::Delete => {
            let Some(src) = configs.iter_mut().find(|c| c.id == source_dock_id) else {
                return DropOutcome::NoOp;
            };
            if src.lock_items {
                return DropOutcome::NoOp;
            }
            let prev = src.items.len();
            src.items.retain(|i| i.id != item_id);
            if src.items.len() != prev {
                DropOutcome::Deleted
            } else {
                DropOutcome::NoOp
            }
        }
        DropTarget::Dock {
            dock_id: dst_id,
            insert_index,
        } if dst_id == source_dock_id => {
            reorder_within_dock(configs, source_dock_id, item_id, insert_index)
        }
        DropTarget::Dock {
            dock_id: dst_id,
            insert_index,
        } => transfer_between_docks(configs, source_dock_id, dst_id, item_id, insert_index),
    }
}

fn reorder_within_dock(
    configs: &mut [DockConfig],
    dock_id: DockId,
    item_id: u64,
    insert_index: usize,
) -> DropOutcome {
    let Some(cfg) = configs.iter_mut().find(|c| c.id == dock_id) else {
        return DropOutcome::NoOp;
    };
    if cfg.lock_items {
        return DropOutcome::NoOp;
    }
    let Some(old_idx) = cfg.items.iter().position(|i| i.id == item_id) else {
        return DropOutcome::NoOp;
    };
    let dest = if insert_index > old_idx {
        insert_index.saturating_sub(1)
    } else {
        insert_index
    }
    .min(cfg.items.len().saturating_sub(1));
    if dest == old_idx {
        return DropOutcome::NoOp;
    }
    let item = cfg.items.remove(old_idx);
    cfg.items.insert(dest, item);
    DropOutcome::Reordered
}

fn transfer_between_docks(
    configs: &mut [DockConfig],
    src_id: DockId,
    dst_id: DockId,
    item_id: u64,
    insert_index: usize,
) -> DropOutcome {
    let src_idx = configs.iter().position(|c| c.id == src_id);
    let dst_idx = configs.iter().position(|c| c.id == dst_id);
    let (Some(si), Some(di)) = (src_idx, dst_idx) else {
        return DropOutcome::NoOp;
    };
    if si == di || configs[si].lock_items || configs[di].lock_items {
        return DropOutcome::NoOp;
    }
    let Some(pos) = configs[si].items.iter().position(|i| i.id == item_id) else {
        return DropOutcome::NoOp;
    };
    let mut item = configs[si].items.remove(pos);
    item.id = configs[di].next_item_id();
    let dest = insert_index.min(configs[di].items.len());
    configs[di].items.insert(dest, item);
    DropOutcome::Transferred
}

fn dock_screen_rect(cfg: &DockConfig, win_x: i32, win_y: i32, sf: f64) -> PixelRect {
    let (w, h) = compute_dock_size(cfg);
    PixelRect {
        x: win_x,
        y: win_y,
        width: (f64::from(w) * sf).round().max(32.0) as u32,
        height: (f64::from(h) * sf).round().max(32.0) as u32,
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

pub fn compute_insert_index(
    cfg: &DockConfig,
    win_x: i32,
    win_y: i32,
    scale_factor: f64,
    cursor: PixelPoint,
) -> usize {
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
    let horiz = cfg.edge.is_horizontal();
    let sf = scale_factor.max(1.0);
    let cursor_main = if horiz { cursor.x } else { cursor.y };
    let origin_main = if horiz { win_x } else { win_y };
    let mut main_pos = pad + 2;
    if !cfg.locked {
        main_pos += 16 + gap;
    }
    for (idx, it) in cfg.items.iter().enumerate() {
        let len = if it.is_separator() {
            10
        } else if horiz {
            tile_w
        } else {
            tile_h
        };
        let mid_logical = f64::from(main_pos) + f64::from(len) * 0.5;
        let mid_phys = origin_main + (mid_logical * sf).round() as i32;
        if cursor_main < mid_phys {
            return idx;
        }
        main_pos += len + gap;
    }
    cfg.items.len()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use asrbox_mod_dock::DockItem;

    use super::*;

    fn sample_dock(id: u64, labels: &[&str]) -> DockConfig {
        let mut cfg = DockConfig::new(id, format!("Док {id}"));
        for (i, lbl) in labels.iter().enumerate() {
            if let Ok(mut it) = DockItem::from_dropped_path((i + 1) as u64, PathBuf::from("a.exe"))
            {
                it.label = (*lbl).to_owned();
                cfg.items.push(it);
            }
        }
        cfg
    }

    #[test]
    fn reorder_transfer_and_delete_work_as_expected() {
        let mut cfgs = vec![sample_dock(1, &["A", "B", "C"]), sample_dock(2, &["X"])];
        let out = apply_item_drop(
            &mut cfgs,
            1,
            1,
            DropTarget::Dock {
                dock_id: 1,
                insert_index: 3,
            },
        );
        assert_eq!(out, DropOutcome::Reordered);
        let labels1: Vec<&str> = cfgs[0].items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels1, vec!["B", "C", "A"]);

        let out2 = apply_item_drop(
            &mut cfgs,
            1,
            2,
            DropTarget::Dock {
                dock_id: 2,
                insert_index: 0,
            },
        );
        assert_eq!(out2, DropOutcome::Transferred);
        let labels2: Vec<&str> = cfgs[1].items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels2, vec!["B", "X"]);

        let moved_id = cfgs[1].items[0].id;
        let out3 = apply_item_drop(&mut cfgs, 2, moved_id, DropTarget::Delete);
        assert_eq!(out3, DropOutcome::Deleted);
        assert_eq!(cfgs[1].items.len(), 1);
    }
}
