# MAP.md — `crates/platform-windows`

Единственный крейт workspace с `unsafe` (каждый блок снабжён комментарием `// SAFETY:`). Реализует контракты `crates/platform-api` через `windows` (`0.61`) для Slint-хоста, нативных Fluent-меню, веерных попапов папок, игрового оверлея, телеметрии, WinHTTP/WebDAV/GitHub, иконок и системного трея.

## Файлы
- `src/lib.rs` — экспорт `WindowsDockHost`, `WindowsIconProvider`, `SingleInstanceGuard`, `JobObject`, `SysTelemetryCollector`, `winhttp_fetch`, `cred_load`, `pick_icon_file`, `pick_multi_files`, `import_path_into_dock_folder`, `import_path_into_dock_folder_named`, `activate_or_launch_target`, `query_running_exe_names`, `resolve_target_exe_name`, `resolve_simple_lnk_exe`, `show_dock_tooltip`, `hide_dock_tooltip`, `launch_system_tool`, `open_item_location`, `open_in_notepad`, `open_url_str`, `query_local_time`, `primary_work_area`, `apply_dwm_frameless_style`, `set_window_opacity_alpha`, `force_redraw_hwnd`, а также хелперов `slint_host`.
- `src/slint_host.rs` — Win32-интеграция для Slint-окон: `apply_window_app_icon`, `set_window_skip_taskbar` (`WS_EX_TOOLWINDOW`/`WS_EX_APPWINDOW`/скрытый владелец + COM `ITaskbarList::DeleteTab`), `move_window_phys`, `set_window_bounds_phys`, `cursor_screen_pos`, а также необрезаемые нативные попапы `show_dock_native_menu`, `show_folder_native_popup` и `show_native_fluent_menu`.
- `src/app_icon.rs` — DPI-aware загрузка встроенной многоразмерной иконки PE (`LoadImageW` + `RT_GROUP_ICON #1`) с bottom-up фолбэком `CreateIconIndirect`, кэшем и `WM_SETICON`.
- `src/autostart.rs` — автозагрузка Windows (`HKCU\...\Run\asrbox`) и Windows Credential Manager (`CredWriteW`/`CredReadW`/`CredDeleteW`).
- `src/fluent_menu.rs` — точка входа и цикл кастомного слоистого Fluent-меню (`show_fluent_popup_menu`), защита от повторного входа и сброс по внешнему клику/фокусу.
- `src/fluent_menu_hook.rs` — scoped `WH_MOUSE_LL` хук (`MenuOutsideHookGuard::install` и `install_drag_friendly` для drag-and-drop в открытые папки), `force_foreground` (`AttachThreadInput`) и флаг `is_fluent_menu_open` (`BUG-012`).
- `src/fluent_menu_win.rs` — Win32-окно `AsrboxFluentMenuWindow`, презентация, вложенные подменю (`min_width: 220`), hit-test и обработка мыши/клавиатуры.
- `src/fluent_menu_layout.rs` — раскладка геометрии Fluent-меню, быстрый верхний ряд (`30 px`) с шагом строк `2 px` и привязка к границам экрана.
- `src/fluent_menu_render.rs` — premultiplied BGRA-рендер Fluent-меню (скругления, тень, красный hover `#E81123` на `✕`, иконки, хоткеи, разделители).
- `src/folder_popup.rs` — модальное слоистое окно веерной сетки папок дока (`AsrboxFolderPopupWindow`, чтение каталога без суффиксов `.lnk`/`.url`, имя `title_override`, shell-иконки, `DragAcceptFiles`/`WM_DROPFILES`, drag-friendly сброс без закрытия при перетаскивании с рабочего стола, кнопка `+ Добавить`).
- `src/folder_popup_render.rs` — раскладка и BGRA-рендер стеклянной веерной сетки папки дока (шапка с `+ Добавить` и `↗ Папка`, сетка до 4 колонок `76×72 px`).
- `src/webdav_wire.rs` — низкоуровневый WinHTTP HTTPS транспорт, парсер URL, Base64 и `ensure_remote_dirs`.
- `src/webdav_http.rs` — фоновые операции WebDAV (`PROPFIND` тест, `PUT` загрузка архива) и очередь `WM_WEBDAV_DONE`.
- `src/webdav_sync.rs` — фоновые WebDAV-операции: обзор папок (`PROPFIND Depth: 1`), создание папок (`MKCOL`) и синхронизация файлов/папок Windows.
- `src/webdav_xml.rs` — парсер WebDAV `PROPFIND` XML (`parse_propfind_xml`), `normalize_dir` и `%XX`-декодирование.
- `src/window.rs` — `WindowsDockHost` (master с треем и `new_worker()`), хранение `FluentPalette`, регистрация классов хоста/оверлея, таймеры, `WM_IPC_WAKE`, `WM_WEBDAV_DONE` и цикл сообщений.
- `src/dock_win.rs` — реализация `DockPlatform` для `WindowsDockHost` (системный трей, диалоги, `open_text_file`, `request_quit`, тема; устаревшие методы Win32-дока сведены к no-op).
- `src/dock_folders.rs` — импорт файлов, ярлыков и системных путей в портативную папку дока (`import_path_into_dock_folder`, `import_path_into_dock_folder_named`: копирование `.lnk`/`.url`, создание `explorer.exe`-`.lnk` для `shell:...`/`::{CLSID}`, `.url` для URI, лёгких `.lnk` через `IShellLinkW` для `.exe`/файлов/папок).
- `src/dock_menu.rs` — Fluent ПКМ-меню док-панели («Создать папку», «Добавить файлы в папку...», «Переименовать...», открытие расположения файла/папки, быстрые действия + подменю положения, слоя, имён, прозрачности и поведения).
- `src/dock_tooltip.rs` — внешний клик-сквозь слоистый Win32 Fluent-тултип (`AsrboxDockTooltipWindow`) над/под/рядом с иконкой док-панели (`show_dock_tooltip`/`hide_dock_tooltip`).
- `src/running.rs` — определение запущенных приложений (`CreateToolhelp32Snapshot` + `EnumWindows` с исключением `Progman`/`WorkerW`/`Shell_TrayWnd`), резолв `.lnk` (`IShellLinkW`), обход фокусировки для командных хостов (`explorer.exe`/`rundll32.exe` и `.lnk` с аргументами) и неблокирующее пробуждение (`ShowWindowAsync` + `AllowSetForegroundWindow`).
- `src/job.rs` — Win32 `JobObject` (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`) для изоляции дочерних процессов модулей без закрытия запущенных из дока программ.
- `src/widget_win.rs` — реализация `WidgetPlatform` для `WindowsDockHost` (слоистые окна игрового оверлея, клик-сквозь, видимость, таймеры, системные утилиты, Fluent-меню, HTTP/секреты; legacy-методы Заметок сведены к no-op).
- `src/widget_proc.rs` — оконная процедура слоистого окна оверлея: клик-сквозь (`HTTRANSPARENT`/`MA_NOACTIVATE`), перетаскивание, 8-сторонний ресайз и управление слоем.
- `src/widget_resize.rs` — геометрия 8-стороннего ресайза (`hit_resize_edges`, `cursor_for_edges`, `compute_resized_rect`).
- `src/widget_menu.rs` — Fluent ПКМ-меню для игрового оверлея с настраиваемой видимостью пунктов (`WidgetMenuVisibility`).
- `src/font_engine.rs` — автоопределение системного шрифта Win11 `Segoe UI Variable` (`Display`/`Text`/`Small` -> фолбэк `Segoe UI`), кэш GDI `HFONT` с `CLEARTYPE_NATURAL_QUALITY` и гамма-блендинг маски текста.
- `src/dwrite_text.rs` — ленивый движок `DirectWrite` (`IDWriteFactory` + `IDWriteGdiInterop`) для плавного сглаживания текста на выбор пользователя.
- `src/dwrite_vtable.rs` — статический COM vtable `IDWriteTextRenderer` без аллокаций на кадр для `dwrite_text`.
- `src/widget_text.rs` — диспетчер рендера текста (`GDI ClearType` / `DirectWrite`) на BGRA-кадр, стеклянный капсульный тултип (`radius: 6 px`, `26 px`) и локальное время.
- `src/overlay_game.rs` — детектор активных игр (D3D fullscreen / borderless покрытие монитора, чёрный список, `extra_games`, rect монитора).
- `src/overlay_telemetry.rs` — фоновый поток телеметрии игрового оверлея (`WM_OVERLAY_DONE`, DWM FPS + 1% low / Гц, GPU/VRAM, CPU, RAM, ICMP-пинг и % потерь).
- `src/sys_telemetry.rs` — `SysTelemetryCollector` (`sample()`) и фоновый поток телеметрии (`WM_TELEMETRY_DONE`, uptime, план питания, `NtQueryTimerResolution`).
- `src/sys_procs.rs` — телеметрия CPU/частоты (`CallNtPowerInformation`), ОЗУ/кэша/PF, топ-5 процессов и дисков (`IOCTL_DISK_PERFORMANCE`).
- `src/sys_gpu.rs` — телеметрия GPU (DXGI VRAM, частота экрана Гц, динамическая загрузка `nvml.dll`).
- `src/sys_net.rs` — телеметрия сети (IPv4, VPN, трафик `GetIfTable2`, ICMP-пинг шлюза и `1.1.1.1` с джиттером и потерями).
- `src/http.rs` — синхронный `fetch_blocking` (для Slint-воркеров) и фоновый WinHTTP GET-клиент с `WM_HTTP_DONE`.
- `src/github_http.rs` — фоновый WinHTTP загрузчик исходного кода GitHub (`zipball`, потоковая запись, `WM_GITHUB_DONE`).
- `src/icons.rs` — извлечение иконок (`IShellItemImageFactory`, WIC, `.url` `IconFile`/`IconIndex`, `PrivateExtractIconsW`/`ExtractIconExW`, восстановление альфы legacy `HICON`).
- `src/icons_lnk.rs` — разрешение `.lnk` (`IShellLinkW`, `is_system_command_host`, `lnk_has_arguments`, `resolve_simple_lnk_exe` с сохранением командных ярлыков в `data/shortcuts/`), парсинг `IconFile=`/`IconIndex=` из `.url`, `SHGetFileInfoW` и `has_explorer_frame_box`.
- `src/tray.rs` — Fluent-иконка в трее и показ кастомного Fluent-меню.
- `src/tray_menu.rs` — сборка `FluentMenuSpec` системного трея (быстрый ряд, Погода/Заметки, фильтр `TrayMenuVisibility`) и декодирование `TrayAction`.
- `src/shell.rs` — диалоги выбора иконки/файлов/папки (`pick_multi_files`), буфер обмена, CSPRNG (`BCryptGenRandom`), запуск `shell:...`/`::{CLSID}` через `explorer.exe`, быстрый запуск `.exe` (`Command::new`) и открытие расположения файла (`ILCreateFromPathW` + `SHOpenFolderAndSelectItems`).
- `src/metrics.rs` — `ProcessMetricsSampler` (RAM, % CPU, GDI/USER, uptime).
- `src/tools_win.rs` — `impl ToolsPlatform for WindowsDockHost` (WebDAV, GitHub, Credential Manager, диалоги файлов, буфер обмена, метрики; legacy-методы Win32-настроек/диагностики/О программе сведены к no-op).
