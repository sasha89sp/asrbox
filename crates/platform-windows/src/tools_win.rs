use std::path::{Path, PathBuf};

use asrbox_platform_api::{
    FluentMenuSpec, FluentPalette, PixelPoint, ProcessMetrics, SettingsInputRects, ToolsPlatform,
    WidgetFrame,
};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::autostart::{
    cred_delete, cred_load, cred_save, is_autostart_enabled, set_autostart_enabled,
};
use crate::fluent_menu::show_fluent_menu;
use crate::github_http::spawn_github_zipball;
use crate::shell::{
    copy_text_to_clipboard, open_in_explorer, open_in_notepad, pick_sync_files_dialog,
    pick_sync_folder_dialog, random_bytes_win,
};
use crate::webdav_http::{spawn_webdav_test, spawn_webdav_upload};
use crate::webdav_sync::{spawn_webdav_list_dir, spawn_webdav_mkcol, spawn_webdav_sync_path};
use crate::window::WindowsDockHost;

impl ToolsPlatform for WindowsDockHost {
    fn open_debug_window(&mut self, _title: &str) -> Result<(), String> {
        Ok(())
    }

    fn update_debug_window(
        &mut self,
        _summary: &str,
        _logs: &str,
        _verbose: bool,
        _file_log: bool,
        _filter_label: &str,
    ) {
    }

    fn is_debug_window_open(&self) -> bool {
        false
    }

    fn open_about_window(&mut self, _title: &str, _content: &str) -> Result<(), String> {
        Ok(())
    }

    fn open_settings_window(
        &mut self,
        _title: &str,
        _width: u32,
        _height: u32,
    ) -> Result<(), String> {
        Ok(())
    }

    fn present_settings_frame(&mut self, _frame: &WidgetFrame, _inputs: SettingsInputRects) {}

    fn apply_settings_theme(&mut self, palette: FluentPalette) {
        self.theme = palette;
    }

    fn set_settings_anim_timer(&mut self, _active: bool) {}

    fn settings_input_text(&self, _slot: u8) -> String {
        String::new()
    }

    fn set_settings_input_text(&self, _slot: u8, _text: &str) {}

    fn is_settings_window_open(&self) -> bool {
        false
    }

    fn settings_client_to_screen(&self, pt: PixelPoint) -> PixelPoint {
        pt
    }

    fn show_fluent_popup_menu(
        &mut self,
        screen_point: PixelPoint,
        spec: &FluentMenuSpec,
        palette: FluentPalette,
    ) -> Result<Option<u32>, String> {
        show_fluent_menu(self.hinstance, self.host_hwnd, screen_point, spec, palette)
    }

    fn cursor_screen_pos(&self) -> PixelPoint {
        let mut pt = POINT::default();
        // SAFETY: Querying cursor screen position on UI thread.
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        PixelPoint { x: pt.x, y: pt.y }
    }

    fn pick_sync_files(&mut self) -> Result<Vec<PathBuf>, String> {
        pick_sync_files_dialog(self.host_hwnd)
    }

    fn pick_sync_folder(&mut self) -> Result<Option<PathBuf>, String> {
        pick_sync_folder_dialog(self.host_hwnd)
    }

    fn is_autostart_enabled(&self) -> bool {
        is_autostart_enabled()
    }

    fn set_autostart_enabled(&self, enabled: bool) -> Result<(), String> {
        set_autostart_enabled(enabled)
    }

    fn cred_save(&self, target: &str, username: &str, secret: &str) -> Result<(), String> {
        cred_save(target, username, secret)
    }

    fn cred_load(&self, target: &str) -> Result<Option<(String, String)>, String> {
        cred_load(target)
    }

    fn cred_delete(&self, target: &str) -> Result<(), String> {
        cred_delete(target)
    }

    fn random_bytes(&self, len: usize) -> Result<Vec<u8>, String> {
        random_bytes_win(len)
    }

    fn github_fetch_zipball(
        &self,
        op_id: u64,
        repo: &str,
        branch: &str,
        token: &str,
        dest_path: &Path,
        include_in_pending_backup: bool,
    ) -> Result<(), String> {
        spawn_github_zipball(
            self.host_hwnd,
            op_id,
            repo.to_owned(),
            branch.to_owned(),
            token.to_owned(),
            dest_path.to_path_buf(),
            include_in_pending_backup,
        );
        Ok(())
    }

    fn webdav_test(
        &self,
        op_id: u64,
        server_id: &str,
        base_url: &str,
        user: &str,
        pass: &str,
    ) -> Result<(), String> {
        spawn_webdav_test(
            self.host_hwnd,
            op_id,
            server_id.to_owned(),
            base_url.to_owned(),
            user.to_owned(),
            pass.to_owned(),
        );
        Ok(())
    }

    fn webdav_upload(
        &self,
        op_id: u64,
        server_id: &str,
        base_url: &str,
        remote_dir: &str,
        remote_name: &str,
        local_path: &Path,
        user: &str,
        pass: &str,
    ) -> Result<(), String> {
        spawn_webdav_upload(
            self.host_hwnd,
            op_id,
            server_id.to_owned(),
            base_url.to_owned(),
            remote_dir.to_owned(),
            remote_name.to_owned(),
            local_path.to_path_buf(),
            user.to_owned(),
            pass.to_owned(),
        );
        Ok(())
    }

    fn webdav_list_dir(
        &self,
        op_id: u64,
        server_id: &str,
        base_url: &str,
        remote_dir: &str,
        user: &str,
        pass: &str,
    ) -> Result<(), String> {
        spawn_webdav_list_dir(
            self.host_hwnd,
            op_id,
            server_id.to_owned(),
            base_url.to_owned(),
            remote_dir.to_owned(),
            user.to_owned(),
            pass.to_owned(),
        );
        Ok(())
    }

    fn webdav_mkcol(
        &self,
        op_id: u64,
        server_id: &str,
        base_url: &str,
        remote_dir: &str,
        user: &str,
        pass: &str,
    ) -> Result<(), String> {
        spawn_webdav_mkcol(
            self.host_hwnd,
            op_id,
            server_id.to_owned(),
            base_url.to_owned(),
            remote_dir.to_owned(),
            user.to_owned(),
            pass.to_owned(),
        );
        Ok(())
    }

    fn webdav_sync_path(
        &self,
        op_id: u64,
        server_id: &str,
        base_url: &str,
        remote_root: &str,
        local_path: &Path,
        user: &str,
        pass: &str,
    ) -> Result<(), String> {
        spawn_webdav_sync_path(
            self.host_hwnd,
            op_id,
            server_id.to_owned(),
            base_url.to_owned(),
            remote_root.to_owned(),
            local_path.to_path_buf(),
            user.to_owned(),
            pass.to_owned(),
        );
        Ok(())
    }

    fn query_process_metrics(&mut self) -> ProcessMetrics {
        self.metrics.sample()
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        copy_text_to_clipboard(self.host_hwnd, text)
    }

    fn open_folder(&self, path: &Path) -> Result<(), String> {
        open_in_explorer(path)
    }

    fn open_text_file(&self, path: &Path) -> Result<(), String> {
        open_in_notepad(path)
    }
}
