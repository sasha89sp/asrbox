# MAP: crates/ui-slint

Полный декларативный UI-слой `asrbox` на Slint (`~1.18`, `winit` + `renderer-software`) с безрамочными стеклянными окнами (`no-frame: true`), нативными скруглениями Windows 11 DWM (`DWMWCP_ROUND`), `LWA_ALPHA` прозрачностью, 8-сторонним ресайзом, векторными иконками и нативными `PopupWindow` меню.

## Файлы Rust

| Файл | Роль |
|---|---|
| `build.rs` | Компиляция `ui/app.slint` со стилем `fluent` через `slint-build` |
| `src/lib.rs` | Экспорт `run_settings_window`, `run_notes_window`, `run_widgets_host`, `run_dock_host`, `run_tray_menu_host`, `selftest_slint_ipc` |
| `src/generated.rs` | Изолированный модуль для макроса `slint::include_modules!()` |
| `src/vibrancy.rs` | Выбор `winit`-бэкенда, DWM-скругления, `LWA_ALPHA`, `WS_EX_TOOLWINDOW`/`ITaskbarList` скрытие из панели задач, атомарный `set_window_bounds`, `window_outer_pos`, `winit_scale_factor`, `focus_window`, 8-сторонний ресайз и хуки |
| `src/win_os.rs` | Кроссплатформенный фасад над `platform-windows` (`DockDropZone`, `FolderPopupOutcome`, `running_exe_paths`, `virtual_screen_rect`, `cursor_screen_pos`, `pick_multi_files`, `import_path_into_dock_folder*`, `show_dock_tooltip`/`hide_dock_tooltip`, `resolve_simple_lnk_exe`, WinHTTP, CredMgr, shell, running, icons, нативные Fluent-попапы) и `WorkerMsg` |
| `src/ipc_proto.rs` | Протоколы `UI_CMD`, `STATUS` (вкл. живые логи диагностики) и `SHOW` (`TrayShowPayload`) + unit-тесты |
| `src/settings_state.rs` | Ленивая синхронизация активной вкладки Настроек, темы, поиска, аккордеонов, бэкапа, синхронизации, живой диагностики и `load_changelog_into_ui` |
| `src/settings_state_tabs.rs` | Загрузка состояния вкладок Док-панели (вкл. `icon_frame_px`), Виджеты и Игровой оверлей |
| `src/settings_bridge.rs` | Контроллер `SettingsWindow` (вкладки `0..=3`, подвкладки `tools-subtab` `0..=2` с автопрокруткой, таймер живой диагностики 1.5 с, `focus_window`), 8-сторонний ресайз, IPC stdin |
| `src/notes_bridge.rs` | Контроллер 3-колоночного `NotesWindow`, `Ctrl+1/2/3`, `Ctrl+Plus/Minus/0` (размер текста `10..28 px`), режим «Только описание», сохранение позиции/размера, нативное ПКМ-меню, автосохранение 450 мс |
| `src/notes_view.rs` | Построение Slint-моделей папок/заметок/задач и нативного ПКМ-меню Заметок (`build_notes_context_menu`, вкл. «Только описание» и размер текста) |
| `src/widgets_runner.rs` | Хост `--worker widgets`: жизненный цикл Погоды, Монитора и Календаря + `SupervisorCmd` |
| `src/widgets_menu.rs` | Общий построитель и декодер нативного Win32 Fluent ПКМ-меню для Погоды, Системного монитора и Календаря |
| `src/widgets_weather.rs` | Контроллер `WeatherWindow`, таймер, защита стартовых bounds, 8-сторонний ресайз, нативное Fluent ПКМ-меню (`weather.cfg`) |
| `src/widgets_weather_data.rs` | Блокирующий fetch (Open-Meteo + гибрид Яндекс `3–7д`) и синхронизация модели Погоды |
| `src/widgets_sysmon.rs` | Контроллер `SysMonitorWindow`, фоновый `SysTelemetryCollector`, асинхронный запуск утилит (`taskmgr`/`ms-settings:display`/`perfmon`/`ncpa.cpl`), нативное Fluent ПКМ-меню |
| `src/widgets_sysmon_view.rs` | Форматирование телеметрии CPU/GPU/ОЗУ/Дисков/Сети/Топ-5 для `SysMonitorWindow` |
| `src/widgets_calendar.rs` | Контроллер `CalendarWindow`, кэш + WinHTTP `.ics`, фильтры периодов, нативное Fluent ПКМ-меню, 8-сторонний ресайз |
| `src/dock_icons.rs` | Кэш 128px Windows-иконок RGBA -> `slint::Image`, кэш имён `.exe` (`resolve_cached_exe_name`) и резолв портативных путей через `resolve_portable_path` |
| `src/dock_drag.rs` | Логика drag-and-drop элементов дока и внешних файлов: порог 10 px, `dock_screen_rect`, `compute_dock_insert_index`, центрированные слоты, слияние в папку (`MergeToFolder`), вложение в папку (`IntoFolder`), вставка рядом, перенос между панелями и удаление (> 36 px) |
| `src/dock_runner.rs` | Хост `--worker dock`: окна в event-loop, портативные пути, единый drag-and-drop (внутрь/между доками, с рабочего стола, из открытых папок дока на док и на рабочий стол), точный индикатор запущенных программ по полному пути `.exe` (`collect_tracked_exe_basenames` + `running_exe_paths`), веерный попап только для портативных папок `data/folders/`, переименование (`DockRenameDialog`), внешние тултипы и ПКМ-меню |
| `src/dock_view.rs` | DPI-aware расчёт геометрии дока (`compute_dock_size`, `compute_dock_rect`), центрированных слотов (`compute_dock_item_slots`, `compute_dock_item_anchor`), 4 режима `DockLabelMode`, синхронизация модели, `build_dock_menu_state` и `apply_native_dock_action` |
| `src/tray_runner.rs` | Фолбэк-хост `--ui-tray` для `TrayMenuWindow` с привязкой к work-area и автоскрытием |

## Файлы Slint (`ui/`)

- `ui/app.slint`, `ui/theme.slint` — токены Concentric Fluent Glass (Dark/Light, 5 акцентов) и модели.
- `ui/components/{asr_logo,window_chrome,controls}.slint` — векторные иконки (`VectorIcon*`, вкл. `VectorIconMenu`), полноширинная перетаскиваемая шапка с красной `✕`, `WindowResizeHandles`, резиновые `GlassSlider`/`CustomComboBox`/`SettingRow` (контейнерный перенос `< 460 px`) и `AccordionCard`.
- `ui/settings*.slint` (`settings`, `settings_general`, `settings_dock`, `settings_widgets`, `settings_overlay`, `settings_tools`) — адаптивное окно Настроек (от `360 px`: Desktop `210 px` / Icon Rail `60 px` / Mobile Hamburger Drawer `☰`, 4 раздела; «Диагностика и логи» и «История версий» встроены в «Общие настройки -> Диагностика и О программе»).
- `ui/notes.slint` — 3-колоночное окно Заметок и задач с нативным ПКМ-меню.
- `ui/widget_{weather,sysmon,calendar}.slint` — 3 десктопных виджета с 8-сторонним ресайзом и вызовом нативного Win32 Fluent ПКМ-меню по отпусканию ПКМ.
- `ui/dock.slint` — стеклянная док-панель с 4 режимами подписей (`0..3`), рамками плиток (`icon-frame-px`), drag-and-drop перестановкой/слиянием в папку/вложением в папку/удалением с акцентным индикатором вставки и подсветкой целевой плитки (`drop-target-item-id`), сигналами `hover-item` и ПКМ-меню.
- `ui/dock_rename.slint` — компактный безрамочный стеклянный диалог переименования папки или ярлыка прямо из ПКМ-меню док-панели (`Enter` — сохранить, `Esc` — отмена).
- `ui/tray_menu.slint` — фолбэк-меню системного трея с векторными кнопками быстрого ряда.
