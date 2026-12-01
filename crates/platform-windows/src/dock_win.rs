use std::collections::HashSet;
use std::path::{Path, PathBuf};

use asrbox_platform_api::{
    BgraFrame, DockMenuAction, DockMenuState, DockPlatform, PixelPoint, PixelRect, TrayAction,
    TrayMenuEntry, TrayModuleFlags, WidgetFrame, WidgetLayer,
};
use windows::Win32::UI::WindowsAndMessaging::PostQuitMessage;

use crate::dock_menu::show_dock_context_menu;
use crate::folder_popup::show_folder_popup_with_title;
use crate::font_engine::set_active_font_renderer;
use crate::query_primary_work_area;
use crate::running::{activate_or_launch_target, query_running_exe_names, resolve_target_exe_name};
use crate::shell::{open_in_notepad, open_item_location, pick_icon_dialog};
use crate::tray::show_tray_context_menu;
use crate::window::WindowsDockHost;

impl DockPlatform for WindowsDockHost {
    fn primary_work_area(&self) -> Result<PixelRect, String> {
        query_primary_work_area()
    }

    fn create_dock_window(
        &mut self,
        _dock_id: u64,
        _title: &str,
        _rect: PixelRect,
    ) -> Result<(), String> {
        Ok(())
    }

    fn destroy_dock_window(&mut self, _dock_id: u64) -> Result<(), String> {
        Ok(())
    }

    fn set_dock_layer(&mut self, _dock_id: u64, _layer: WidgetLayer) -> Result<(), String> {
        Ok(())
    }

    fn present_dock_frame(
        &mut self,
        _dock_id: u64,
        _rect: PixelRect,
        _frame: &BgraFrame,
    ) -> Result<(), String> {
        Ok(())
    }

    fn present_dock_widget_frame(
        &mut self,
        _dock_id: u64,
        _rect: PixelRect,
        _frame: &WidgetFrame,
    ) -> Result<(), String> {
        Ok(())
    }

    fn set_dock_tooltip(&mut self, _dock_id: u64, text: Option<&str>) -> Result<(), String> {
        self.show_tooltip_text(text)
    }

    fn set_animation_timer(&mut self, _dock_id: u64, _active: bool) -> Result<(), String> {
        Ok(())
    }

    fn set_running_poll_timer(&mut self, _active: bool) -> Result<(), String> {
        Ok(())
    }

    fn query_running_exe_names(&self) -> HashSet<String> {
        query_running_exe_names()
    }

    fn resolve_target_exe_name(&self, path: &Path) -> Option<String> {
        resolve_target_exe_name(path)
    }

    fn show_dock_menu(
        &mut self,
        _dock_id: u64,
        screen_point: PixelPoint,
        state: &DockMenuState,
    ) -> Result<Option<DockMenuAction>, String> {
        show_dock_context_menu(
            self.hinstance,
            self.host_hwnd,
            screen_point,
            state,
            self.theme,
        )
    }

    fn show_tray_menu(
        &mut self,
        screen_point: PixelPoint,
        docks: &[TrayMenuEntry],
        flags: TrayModuleFlags,
    ) -> Result<Option<TrayAction>, String> {
        show_tray_context_menu(
            self.hinstance,
            self.host_hwnd,
            screen_point,
            docks,
            flags,
            self.theme,
        )
    }

    fn show_dock_folder_popup(
        &mut self,
        _dock_id: u64,
        folder_path: &Path,
        anchor_rect: PixelRect,
    ) -> Result<Option<PathBuf>, String> {
        show_folder_popup_with_title(self.hinstance, folder_path, None, anchor_rect, self.theme)
    }

    fn pick_icon_file(&mut self) -> Result<Option<PathBuf>, String> {
        pick_icon_dialog(self.host_hwnd)
    }

    fn activate_or_launch_target(&self, path: &Path, focus_running: bool) -> Result<bool, String> {
        activate_or_launch_target(path, focus_running)
    }

    fn open_item_location(&self, path: &Path) -> Result<(), String> {
        open_item_location(path)
    }

    fn open_text_file(&self, path: &Path) -> Result<(), String> {
        open_in_notepad(path)
    }

    fn set_theme(&mut self, palette: asrbox_platform_api::FluentPalette) {
        self.theme = palette;
        set_active_font_renderer(palette.font_renderer);
    }

    fn request_quit(&mut self) {
        // SAFETY: Posting WM_QUIT terminates the UI message loop cleanly.
        unsafe {
            PostQuitMessage(0);
        }
    }
}
