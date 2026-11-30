# MAP: crates/mod-settings

> Контракты действий (`SettingsAction`), DTO и хранилище раскрытых аккордеонов (`settings_ui.cfg`) для окна Настроек (`crates/ui-slint`).
> Зависит только от `crates/core` и `crates/platform-api` (без `unsafe`, без Win32 UI).

## Файлы
- `src/lib.rs` — публичные реэкспорты типов, действий, i18n и хранилища аккордеонов.
- `src/actions.rs` — `SettingsAction` (включая `NotesToggleDescriptionOnly`, `NotesSetFontSize`), `ComboKind` и `SliderKind`.
- `src/types.rs` — DTO (`SettingsTab`, 4 `WidgetSubTab`, `SettingsSnapshot`, `WeatherSettingsView`, `NotesSettingsView`, `GitHubBackupView`, `ModuleStatusView`).
- `src/i18n.rs` — мгновенная RU/EN локализация (`tr`).
- `src/ui_state_store.rs` — загрузка/сохранение раскрытых аккордеонов в `data/config/settings_ui.cfg`.
- `src/tests.rs` — модульные тесты `i18n`, `SettingsTab`/`WidgetSubTab` и сохранения `settings_ui.cfg`.
