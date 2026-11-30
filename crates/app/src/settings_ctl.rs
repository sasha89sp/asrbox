#![cfg(windows)]

use asrbox_core::{save_modules_config, ModuleId};
use asrbox_mod_debug::LogLevel;
use asrbox_mod_settings::{SettingsAction, SettingsTab, WidgetSubTab};
use asrbox_platform_api::{DockPlatform, ToolsPlatform, WidgetPlatform};

use crate::supervisor::runs_as_worker;
use crate::AppController;

impl AppController {
    pub(crate) fn open_settings_tab<H: DockPlatform + WidgetPlatform + ToolsPlatform>(
        &mut self,
        host: &mut H,
        tab: SettingsTab,
    ) {
        self.open_slint_settings(host, tab, WidgetSubTab::Calendar);
    }

    pub(crate) fn open_widgets_subtab<H: DockPlatform + WidgetPlatform + ToolsPlatform>(
        &mut self,
        host: &mut H,
        sub: WidgetSubTab,
    ) {
        self.open_slint_settings(host, SettingsTab::Widgets, sub);
    }

    pub(crate) fn render_settings_ui<H: ToolsPlatform>(&mut self, host: &mut H) {
        self.notify_slint_refresh(host, false);
    }

    pub(crate) fn apply_settings_action<H: DockPlatform + WidgetPlatform + ToolsPlatform>(
        &mut self,
        host: &mut H,
        action: SettingsAction,
    ) {
        let now = host.local_time_now();
        match action {
            SettingsAction::SetIsolation(mode) => {
                if self.modules_cfg.isolation != mode {
                    self.modules_cfg.isolation = mode;
                    self.persist_modules_cfg();
                    self.sync_runtime_modules(host);
                    self.debug.log(
                        now,
                        LogLevel::Info,
                        "app",
                        format!("Режим изоляции -> {}", mode.as_str()),
                    );
                }
            }
            SettingsAction::SetAutostart(enabled) => {
                let res = host.set_autostart_enabled(enabled);
                let msg = if enabled {
                    "Автозагрузка с Windows включена"
                } else {
                    "Автозагрузка с Windows отключена"
                };
                self.log_io_result(now, "app", msg, res);
            }
            SettingsAction::SetModuleEnabled { id, enabled } => {
                if id == ModuleId::Overlay && !enabled {
                    self.overlay_setup_mode = false;
                }
                self.modules_cfg.set_enabled(id, enabled);
                self.persist_modules_cfg();
                self.sync_runtime_modules(host);
                self.debug.log(
                    now,
                    LogLevel::Info,
                    "app",
                    format!(
                        "Модуль {} -> {}",
                        id.as_str(),
                        if enabled { "ВКЛ" } else { "ВЫКЛ" }
                    ),
                );
            }
            SettingsAction::RestartModule(id) => {
                if runs_as_worker(&self.modules_cfg, id) {
                    match self.supervisor.restart_module(id) {
                        Ok(pid) => self.debug.log(
                            now,
                            LogLevel::Info,
                            "app",
                            format!("Перезапущен {} (PID {pid})", id.as_str()),
                        ),
                        Err(e) => self.debug.log(now, LogLevel::Error, "app", e),
                    }
                } else {
                    self.reload_module_config(host, id);
                }
            }
            SettingsAction::RestartAllModules => {
                for id in ModuleId::ALL {
                    if !self.modules_cfg.is_enabled(id) {
                        continue;
                    }
                    if runs_as_worker(&self.modules_cfg, id) {
                        match self.supervisor.restart_module(id) {
                            Ok(pid) => self.debug.log(
                                now,
                                LogLevel::Info,
                                "app",
                                format!("Перезапущен {} (PID {pid})", id.as_str()),
                            ),
                            Err(e) => self.debug.log(now, LogLevel::Error, "app", e),
                        }
                    } else {
                        self.reload_module_config(host, id);
                    }
                }
            }
            SettingsAction::OpenDocksConfig => {
                let _ = ToolsPlatform::open_text_file(host, &self.paths.docks_cfg);
            }
            SettingsAction::OpenWidgetsConfig => {
                let _ = ToolsPlatform::open_text_file(host, &self.paths.widgets_cfg);
            }
            SettingsAction::SetDebugVerbose(on) => {
                if self.debug.verbose_trace() != on {
                    self.debug.toggle_verbose(now);
                }
            }
            SettingsAction::SetDebugFileLog(on) => {
                if self.debug.file_logging() != on {
                    self.debug.toggle_file_logging(now);
                }
            }
            SettingsAction::OpenDataFolder => {
                let _ = std::fs::create_dir_all(&self.paths.data_dir);
                let _ = host.open_folder(&self.paths.data_dir);
            }
            other => {
                if !self.apply_general_setting(host, &other)
                    && !self.apply_dock_setting(host, &other)
                    && !self.apply_overlay_setting(host, &other)
                {
                    self.apply_widget_setting(host, &other);
                }
            }
        }
    }

    pub(crate) fn persist_modules_cfg(&self) {
        let path = self.paths.data_dir.join("config").join("modules.cfg");
        let _ = save_modules_config(&path, &self.modules_cfg);
    }
}
