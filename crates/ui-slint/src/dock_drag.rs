use asrbox_mod_dock::{DockConfig, DockId, DockItem};
use asrbox_platform_api::{PixelPoint, PixelRect};

use crate::dock_view::{compute_dock_item_slots, compute_dock_size, DockItemSlotRect};

pub const DRAG_THRESHOLD_PX: i32 = 10;
const DROP_MARGIN_LOGICAL: f64 = 36.0;

#[derive(Debug, Clone)]
pub struct DockItemDragState {
    pub source_dock_id: DockId,
    pub item_id: u64,
    pub item_label: String,
    pub is_separator: bool,
    pub is_folder: bool,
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
    IntoFolder {
        dock_id: DockId,
        target_item_id: u64,
    },
    MergeToFolder {
        dock_id: DockId,
        target_item_id: u64,
    },
    LockedDock,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalDropTarget {
    IntoFolder { target_item_id: u64 },
    MergeToFolder { target_item_id: u64 },
    InsertAt { insert_index: usize },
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
        is_folder: bool,
        start_screen: PixelPoint,
    ) -> Self {
        Self {
            source_dock_id,
            item_id,
            item_label,
            is_separator,
            is_folder,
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

pub fn find_drop_target<F>(
    configs: &[DockConfig],
    bounds: &[DockWindowBounds],
    drag: &DockItemDragState,
    cursor: PixelPoint,
    is_folder: F,
) -> DropTarget
where
    F: Fn(&DockItem) -> bool,
{
    let mut best: Option<(i32, &DockConfig, DockWindowBounds)> = None;
    for &b in bounds {
        let Some(cfg) = configs.iter().find(|c| c.id == b.dock_id && c.enabled) else {
            continue;
        };
        let sf = b.scale_factor.max(1.0);
        let rect = dock_screen_rect(cfg, b.x, b.y, sf);
        let dist = rect_distance(rect, cursor);
        let margin = (DROP_MARGIN_LOGICAL * sf).round() as i32;
        if dist <= margin && best.is_none_or(|(bd, _, _)| dist < bd) {
            best = Some((dist, cfg, b));
        }
    }
    let Some((dist, cfg, b)) = best else {
        return DropTarget::Delete;
    };
    if cfg.lock_items {
        return DropTarget::LockedDock;
    }
    let sf = b.scale_factor.max(1.0);
    let slots = compute_dock_item_slots(cfg, b.x, b.y, sf);
    let can_nest = dist == 0 && !drag.is_separator && !drag.is_folder;
    if can_nest {
        let skip_id = (cfg.id == drag.source_dock_id).then_some(drag.item_id);
        let hit = detect_slot_center_action(cfg, &slots, cursor, skip_id, 0.18, 0.25, &is_folder);
        if let Some(hit) = hit {
            return match hit {
                SlotAction::IntoFolder(target_item_id) => DropTarget::IntoFolder {
                    dock_id: cfg.id,
                    target_item_id,
                },
                SlotAction::MergeToFolder(target_item_id) => DropTarget::MergeToFolder {
                    dock_id: cfg.id,
                    target_item_id,
                },
            };
        }
    }
    DropTarget::Dock {
        dock_id: cfg.id,
        insert_index: compute_insert_index(cfg, &slots, cursor),
    }
}

pub fn find_external_drop_target<F>(
    cfg: &DockConfig,
    win_x: i32,
    win_y: i32,
    scale_factor: f64,
    cursor: PixelPoint,
    is_folder: F,
) -> ExternalDropTarget
where
    F: Fn(&DockItem) -> bool,
{
    let sf = scale_factor.max(1.0);
    let slots = compute_dock_item_slots(cfg, win_x, win_y, sf);
    let hit = detect_slot_center_action(cfg, &slots, cursor, None, 0.12, 0.22, &is_folder);
    if let Some(hit) = hit {
        return match hit {
            SlotAction::IntoFolder(target_item_id) => {
                ExternalDropTarget::IntoFolder { target_item_id }
            }
            SlotAction::MergeToFolder(target_item_id) => {
                ExternalDropTarget::MergeToFolder { target_item_id }
            }
        };
    }
    ExternalDropTarget::InsertAt {
        insert_index: compute_insert_index(cfg, &slots, cursor),
    }
}

enum SlotAction {
    IntoFolder(u64),
    MergeToFolder(u64),
}

fn detect_slot_center_action<F>(
    cfg: &DockConfig,
    slots: &[DockItemSlotRect],
    cursor: PixelPoint,
    skip_item_id: Option<u64>,
    folder_edge_frac: f64,
    icon_edge_frac: f64,
    is_folder: &F,
) -> Option<SlotAction>
where
    F: Fn(&DockItem) -> bool,
{
    let horiz = cfg.edge.is_horizontal();
    for slot in slots {
        if slot.is_separator || skip_item_id == Some(slot.item_id) {
            continue;
        }
        if !rect_contains(slot.rect, cursor) {
            continue;
        }
        let (start, len, cur) = if horiz {
            (slot.rect.x, slot.rect.width as i32, cursor.x)
        } else {
            (slot.rect.y, slot.rect.height as i32, cursor.y)
        };
        if len <= 0 {
            continue;
        }
        let frac = f64::from(cur - start) / f64::from(len);
        let target_item = cfg.items.get(slot.index)?;
        if is_folder(target_item) {
            if frac >= folder_edge_frac && frac <= 1.0 - folder_edge_frac {
                return Some(SlotAction::IntoFolder(slot.item_id));
            }
        } else if frac >= icon_edge_frac && frac <= 1.0 - icon_edge_frac {
            return Some(SlotAction::MergeToFolder(slot.item_id));
        }
        return None;
    }
    None
}

pub fn apply_item_drop(
    configs: &mut [DockConfig],
    source_dock_id: DockId,
    item_id: u64,
    target: DropTarget,
) -> DropOutcome {
    match target {
        DropTarget::LockedDock
        | DropTarget::IntoFolder { .. }
        | DropTarget::MergeToFolder { .. } => DropOutcome::NoOp,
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

pub fn dock_screen_rect(cfg: &DockConfig, win_x: i32, win_y: i32, sf: f64) -> PixelRect {
    let (w, h) = compute_dock_size(cfg);
    PixelRect {
        x: win_x,
        y: win_y,
        width: (f64::from(w) * sf).round().max(32.0) as u32,
        height: (f64::from(h) * sf).round().max(32.0) as u32,
    }
}

pub fn compute_dock_insert_index(
    cfg: &DockConfig,
    win_x: i32,
    win_y: i32,
    scale_factor: f64,
    pt: PixelPoint,
) -> usize {
    let slots = compute_dock_item_slots(cfg, win_x, win_y, scale_factor.max(1.0));
    compute_insert_index(cfg, &slots, pt)
}

fn rect_contains(r: PixelRect, pt: PixelPoint) -> bool {
    pt.x >= r.x && pt.y >= r.y && pt.x < r.x + r.width as i32 && pt.y < r.y + r.height as i32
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

fn compute_insert_index(cfg: &DockConfig, slots: &[DockItemSlotRect], pt: PixelPoint) -> usize {
    let horiz = cfg.edge.is_horizontal();
    let cursor_main = if horiz { pt.x } else { pt.y };
    for slot in slots {
        let mid = if horiz {
            slot.rect.x + (slot.rect.width as i32) / 2
        } else {
            slot.rect.y + (slot.rect.height as i32) / 2
        };
        if cursor_main < mid {
            return slot.index;
        }
    }
    cfg.items.len()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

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

    #[test]
    fn center_drop_merges_or_enters_folder_and_edge_inserts() {
        let cfg = sample_dock(1, &["App", "Folder"]);
        let slots = compute_dock_item_slots(&cfg, 100, 200, 1.0);
        let app_slot = slots[0].rect;
        let fld_slot = slots[1].rect;
        let is_folder = |it: &DockItem| it.label == "Folder";

        let app_center = PixelPoint {
            x: app_slot.x + (app_slot.width as i32) / 2,
            y: app_slot.y + (app_slot.height as i32) / 2,
        };
        assert_eq!(
            find_external_drop_target(&cfg, 100, 200, 1.0, app_center, is_folder),
            ExternalDropTarget::MergeToFolder { target_item_id: 1 }
        );

        let fld_center = PixelPoint {
            x: fld_slot.x + (fld_slot.width as i32) / 2,
            y: fld_slot.y + (fld_slot.height as i32) / 2,
        };
        assert_eq!(
            find_external_drop_target(&cfg, 100, 200, 1.0, fld_center, is_folder),
            ExternalDropTarget::IntoFolder { target_item_id: 2 }
        );

        let left_edge = PixelPoint {
            x: app_slot.x + 2,
            y: app_slot.y + (app_slot.height as i32) / 2,
        };
        assert_eq!(
            find_external_drop_target(&cfg, 100, 200, 1.0, left_edge, is_folder),
            ExternalDropTarget::InsertAt { insert_index: 0 }
        );

        let drag = DockItemDragState::begin(
            1,
            1,
            "App".to_owned(),
            false,
            false,
            PixelPoint { x: 0, y: 0 },
        );
        let bounds = [DockWindowBounds {
            dock_id: 1,
            x: 100,
            y: 200,
            scale_factor: 1.0,
        }];
        let cfgs = [cfg];
        assert_eq!(
            find_drop_target(&cfgs, &bounds, &drag, fld_center, is_folder),
            DropTarget::IntoFolder {
                dock_id: 1,
                target_item_id: 2,
            }
        );
    }
}
