#![cfg(windows)]

use std::env;
use std::path::PathBuf;

use asrbox_core::SupervisorCmd;
use asrbox_mod_about::AppPaths;
use asrbox_mod_debug::LogLevel;
use asrbox_mod_dock::load_docks_from_file;
use asrbox_mod_settings::{BrowserTab, SettingsTab};
use asrbox_mod_widgets::{load_sysmon_config, load_weather_config, load_widget_config};
use asrbox_platform_api::{
    DockPlatform, PixelPoint, ToolsPlatform, TrayAction, TrayMenuEntry, TrayModuleFlags,
    WidgetPlatform,
};

use crate::{AppController, APP_VERSION};

pub(crate) fn resolve_app_paths() -> AppPaths {
    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("asrbox.exe"));
    let base = exe
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    AppPaths::from_exe_and_data(exe, base.join("data"))
}

impl AppController {
    pub(crate) fn on_tray<H: DockPlatform + WidgetPlatform + ToolsPlatform>(
        &mut self,
        host: &mut H,
        screen: PixelPoint,
    ) {
        self.debug.record_event("app", "tray_menu");
        let entries = self.current_tray_entries();
        let cal_vis = load_widget_config(&self.paths.widgets_cfg)
            .map(|c| c.visible)
            .unwrap_or(true);
        let sys_vis = load_sysmon_config(&self.paths.sysmon_cfg)
            .map(|c| c.visible)
            .unwrap_or(true);
        let weather_vis = load_weather_config(&self.paths.weather_cfg)
            .map(|c| c.visible)
            .unwrap_or(true);
        let notes_vis = self.slint_ui.is_notes_open();
        let flags = TrayModuleFlags {
            dock_module_enabled: self.modules_cfg.dock_enabled,
            widgets_module_enabled: self.modules_cfg.widgets_enabled,
            overlay_module_enabled: self.modules_cfg.overlay_enabled,
            overlay_setup_mode: self.overlay_setup_mode,
            calendar_visible: cal_vis,
            sys_monitor_visible: sys_vis,
            weather_visible: weather_vis,
            notes_visible: notes_vis,
            autostart_enabled: host.is_autostart_enabled(),
            menu_vis: self.menus_cfg.tray,
        };
        match host.show_tray_menu(screen, &entries, flags) {
            Ok(Some(action)) => self.apply_tray_action(host, action),
            Ok(None) => {}
            Err(_) => {
                let _ = self.slint_ui.show_tray_menu(screen, &entries, flags);
            }
        }
    }

    fn current_tray_entries(&self) -> Vec<TrayMenuEntry> {
        load_docks_from_file(&self.paths.docks_cfg)
            .unwrap_or_default()
            .into_iter()
            .map(|d| TrayMenuEntry {
                dock_id: d.id,
                title: d.name,
                enabled: d.enabled,
            })
            .collect()
    }

    pub(crate) fn apply_tray_action<H: DockPlatform + WidgetPlatform + ToolsPlatform>(
        &mut self,
        host: &mut H,
        action: TrayAction,
    ) {
        use asrbox_mod_backup::BackupMode;
        let now = host.local_time_now();
        match action {
            TrayAction::OpenSettings => self.open_settings_tab(host, SettingsTab::General),
            TrayAction::ToggleAutostart => {
                let next = !host.is_autostart_enabled();
                let res = host.set_autostart_enabled(next);
                let msg = if next {
                    "Трей: автозагрузка включена"
                } else {
                    "Трей: автозагрузка отключена"
                };
                self.log_io_result(now, "app", msg, res);
                self.render_settings_ui(host);
            }
            TrayAction::ToggleDockModule => {
                self.modules_cfg.dock_enabled = !self.modules_cfg.dock_enabled;
                self.persist_modules_cfg();
                self.sync_runtime_modules(host);
                self.render_settings_ui(host);
            }
            TrayAction::ToggleWidgetsModule => {
                self.modules_cfg.widgets_enabled = !self.modules_cfg.widgets_enabled;
                self.persist_modules_cfg();
                self.sync_runtime_modules(host);
                self.render_settings_ui(host);
            }
            TrayAction::AddDock => {
                self.send_or_run_dock_cmd(host, SupervisorCmd::AddDock);
                self.debug
                    .log(now, LogLevel::Info, "dock", "Трей: добавлена док-панель");
            }
            TrayAction::ToggleDock(id) => {
                self.send_or_run_dock_cmd(host, SupervisorCmd::ToggleDock(id));
                self.debug
                    .log(now, LogLevel::Info, "dock", format!("Трей: док {id}"));
            }
            TrayAction::RemoveDock(id) => {
                self.send_or_run_dock_cmd(host, SupervisorCmd::RemoveDock(id));
                self.debug.log(
                    now,
                    LogLevel::Info,
                    "dock",
                    format!("Трей: удалён док {id}"),
                );
            }
            TrayAction::OpenDockConfig => {
                let res = ToolsPlatform::open_text_file(host, &self.paths.docks_cfg);
                self.log_io_result(now, "dock", "Трей: открыт docks.cfg", res);
            }
            TrayAction::ToggleCalendarWidget => {
                self.safe_mode = false;
                self.send_or_run_widgets_cmd(host, SupervisorCmd::ToggleCalendar);
            }
            TrayAction::RefreshCalendarWidget => {
                self.send_or_run_widgets_cmd(host, SupervisorCmd::RefreshCalendar);
            }
            TrayAction::OpenWidgetConfig => {
                let res = ToolsPlatform::open_text_file(host, &self.paths.widgets_cfg);
                self.log_io_result(now, "widgets", "Трей: открыт widgets.cfg", res);
            }
            TrayAction::ToggleSysMonitorWidget => {
                self.safe_mode = false;
                self.send_or_run_widgets_cmd(host, SupervisorCmd::ToggleSysMonitor);
            }
            TrayAction::RefreshSysMonitorWidget => {
                self.send_or_run_widgets_cmd(host, SupervisorCmd::RefreshSysMonitor);
            }
            TrayAction::OpenSysMonitorConfig => {
                let res = ToolsPlatform::open_text_file(host, &self.paths.sysmon_cfg);
                self.log_io_result(now, "widgets", "Трей: открыт sysmon.cfg", res);
            }
            TrayAction::ToggleWeatherWidget => {
                self.safe_mode = false;
                self.send_or_run_widgets_cmd(host, SupervisorCmd::ToggleWeather);
            }
            TrayAction::RefreshWeatherWidget => {
                self.send_or_run_widgets_cmd(host, SupervisorCmd::RefreshWeather);
            }
            TrayAction::ToggleNotesWidget => {
                self.safe_mode = false;
                self.toggle_slint_notes(host);
            }
            TrayAction::ToggleOverlayModule => {
                self.modules_cfg.overlay_enabled = !self.modules_cfg.overlay_enabled;
                if !self.modules_cfg.overlay_enabled {
                    self.overlay_setup_mode = false;
                }
                self.persist_modules_cfg();
                self.sync_runtime_modules(host);
                self.render_settings_ui(host);
            }
            TrayAction::ToggleOverlaySetupMode => {
                let next = !self.overlay_setup_mode;
                self.set_overlay_setup_mode(host, next);
                self.render_settings_ui(host);
            }
            TrayAction::OpenOverlayTab => self.open_settings_tab(host, SettingsTab::Overlay),
            TrayAction::OpenOverlayConfig => {
                let res = ToolsPlatform::open_text_file(host, &self.paths.overlay_cfg);
                self.log_io_result(now, "overlay", "Трей: открыт overlay.cfg", res);
            }
            TrayAction::BackupSettingsNow => {
                match self.backup.run_backup(host, BackupMode::SettingsOnly, now) {
                    Ok(m) => self.debug.log(now, LogLevel::Info, "backup", m),
                    Err(e) => self.debug.log(now, LogLevel::Error, "backup", e),
                }
                self.render_settings_ui(host);
            }
            TrayAction::BackupFullNow => {
                match self
                    .backup
                    .run_backup(host, BackupMode::FullAppAndSettings, now)
                {
                    Ok(m) => self.debug.log(now, LogLevel::Info, "backup", m),
                    Err(e) => self.debug.log(now, LogLevel::Error, "backup", e),
                }
                self.render_settings_ui(host);
            }
            TrayAction::OpenBackupTab => self.open_settings_tab(host, SettingsTab::General),
            TrayAction::OpenDebugWindow => {
                self.open_browser_tab(host, BrowserTab::Diagnostics);
            }
            TrayAction::OpenAboutWindow => {
                self.open_browser_tab(host, BrowserTab::VersionHistory);
            }
            TrayAction::Exit => {
                self.slint_ui.stop_all();
                self.supervisor.stop_all();
                host.request_quit();
            }
        }
    }

    pub(crate) fn log_io_result(
        &mut self,
        now: asrbox_platform_api::LocalDateTime,
        module: &'static str,
        ok_msg: &str,
        res: Result<(), String>,
    ) {
        match res {
            Ok(()) => self.debug.log(now, LogLevel::Info, module, ok_msg),
            Err(e) => self.debug.log(now, LogLevel::Error, module, e),
        }
    }
}

pub(crate) fn install_crash_log_hook(logs_dir: &std::path::Path) {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    let dir = logs_dir.to_path_buf();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = fs::create_dir_all(&dir);
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("crash.log"))
        {
            let loc = info.location().map_or_else(
                || "unknown".to_owned(),
                |l| format!("{}:{}:{}", l.file(), l.line(), l.column()),
            );
            let msg = info
                .payload()
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
                .unwrap_or("<non-string panic>");
            let _ = writeln!(
                file,
                "[v{APP_VERSION}] pid={} panic at {loc}: {msg}",
                std::process::id()
            );
        }
        prev(info);
    }));
}
