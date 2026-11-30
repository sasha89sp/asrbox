# MAP.md — `crates/app`

Исполняемый бинарник `asrbox.exe`. Работает как мастер-супервизор (системный трей, бэкап/AES-256/GitHub/WebDAV/синхронизация) с изолированными Slint-воркерами (`--worker dock|widgets`), игровым оверлеем (`--worker overlay` или `--inproc`) и Slint-окнами (`--ui-settings`, `--ui-notes`, `--ui-tray`).

## Файлы
- `build.rs` — zero-dependency генератор Win32-ресурса `.res` (`RT_GROUP_ICON` + 7 размеров 16..256 px) для встраивания фирменной иконки «Стеклянный блок ASR» в `asrbox.exe`.
- `src/main.rs` — точка входа, CLI (`--version`, `--selftest`, `--safe-mode`, `--inproc`, `--worker`, `--ui-settings`, `--ui-notes`, `--ui-tray`, `--parent-pid`) и `AppController` (включая автооткрытие/восстановление Заметок).
- `src/supervisor.rs` — `ModuleSupervisor`: запуск/остановка процессов модулей в Win32 `JobObject`, stdin/stdout IPC и автоперезапуск при сбое (Slint Dock/Widgets всегда работают как воркеры).
- `src/slint_ui.rs` — `SlintUiBridge`: запуск/остановка и stdin/stdout IPC дочерних Slint-процессов (`--ui-settings`, `--ui-notes`, `--ui-tray`) в `JobObject`.
- `src/slint_dispatch.rs` — синхронизация `UiRuntimeStatus` и маршрутизация команд общих настроек, бэкапа, WebDAV, GitHub, синхронизации, диагностики и трея из Slint.
- `src/slint_dispatch_dock.rs` — маршрутизация команд Slint для вкладки «Док-панели» (выбор, параметры, ярлыки/папки, меню ПКМ).
- `src/slint_dispatch_tabs.rs` — маршрутизация команд Slint для трея (`tray_action`/`tray_toggle_theme`), вкладок «Виджеты» (включая `notes_toggle_description_only`, `notes_set_font_size`) и «Игровой оверлей».
- `src/worker.rs` — точка входа воркеров (`--worker dock|widgets` -> Slint `run_dock_host`/`run_widgets_host`; `--worker overlay` -> `run_overlay_worker`).
- `src/worker_overlay.rs` — изолированный цикл воркера игрового оверлея (`--worker overlay`) и интеграция настроек/режима настройки с `AppController`.
- `src/dock_shortcuts.rs` — реэкспорт портативного копирования/очистки `.lnk`/`.url` из `asrbox_mod_dock::shortcuts`.
- `src/backup_ctl.rs` — `BackupController`: локальные `.zip`-бэкапы (`mod-backup`), мультисерверная выгрузка, WebDAV-черновик и синхронизация файлов/папок.
- `src/github_ctl.rs` — шифрование бэкапов AES-256 (Credential Manager + CSPRNG) и скачивание/включение в бэкап исходного кода с GitHub.
- `src/webdav_ctl.rs` — управление серверами WebDAV (`WebDavStore`), Credential Manager, тест/обзор/создание папок и обработка `WebDavResult`.
- `src/sync_ctl.rs` — периодическая и ручная синхронизация произвольных файлов и папок Windows (`sync.cfg`).
- `src/settings_ctl.rs` — координация сохранения конфигов, уведомления воркеров и открытия окна Настроек (`--ui-settings`).
- `src/settings_general.rs` — обработка действий раздела «Общие настройки» (дизайн-тема, тема, акцент, язык, контекстные меню, бэкап/AES-256/GitHub/WebDAV, подтверждённый сброс).
- `src/settings_weather_notes.rs` — применение настроек виджетов Погоды (Open-Meteo / Яндекс.Погода + API-ключ в Credential Manager, `1/3/7` дней, город) и Заметок (`weather.cfg`, `notes.cfg`, `description_only`, `font_size_px`).
- `src/settings_widgets.rs` — применение настроек док-панелей (`docks.cfg`, включая открытие папки и удаление значка) и виджетов Календаря/Монитора (`widgets.cfg`, `sysmon.cfg`).
- `src/tools.rs` — мгновенное встроенное Fluent-меню трея, `apply_tray_action`, пути `resolve_app_paths`, crash-hook и диагностический отчёт.
- `src/worker_bus.rs` — маршрутизация `SupervisorCmd`/`WorkerMsg` между супервизором и воркерами.
- `src/selftest.rs` — кроссплатформенный `--selftest` (ядро, тема/логотип, доки, все 4 виджета, включая `description_only`/`font_size_px` Заметок, оверлей).
- `src/selftest_tools.rs` — кроссплатформенный `--selftest` для `mod-settings`, `mod-backup` (AES-256 + GitHub), `mod-webdav`, `mod-debug` и `mod-about`.
