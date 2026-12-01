# MAP.md — `crates/mod-dock`

Конфигурация, режимы имён, портативные ярлыки/папки и хранилище неограниченного числа док-панелей (`specs/mod-dock.md`). UI-слой перенесён в `crates/ui-slint` (`--worker dock`).
Без `unsafe`, без `unwrap()`/`expect()`, без прямых вызовов WinAPI.

## Файлы
- `src/lib.rs` — публичный API крейта, реэкспорт типов, `icon_request_for_item` и `apply_menu_action`.
- `src/config.rs` — `DockRegistry`, `DockConfig`, `DockItem`, `DockEdge`, `DockAlignment`, `IconSource`, `HoverZoomConfig` и валидация.
- `src/labels.rs` — 4 индивидуальных режима отображения имён (`DockLabelMode`) и `default_label_for_path`.
- `src/portable.rs` — портативные относительные пути `data/...` (`portable_base_dir`, `is_virtual_shell_path`, `to_portable_path`, `resolve_portable_path`) с сохранением виртуальных путей (`shell:...`, `::{CLSID}`, URI) и автовосстановлением старых абсолютных путей после переноса программы (`normalize_docks_portable_paths`).
- `src/shortcuts.rs` — портативное копирование `.lnk`/`.url` в `data/shortcuts/`, создание/импорт портативных папок дока в `data/folders/` (`create_dock_folder`, `is_shortcut_only_dir`, `import_shortcut_dir`) и очистка неиспользуемых копий с поддержкой относительных путей.
- `src/storage.rs` — портативное сохранение и загрузка неограниченного числа док-панелей (`label_mode`, `layer`, `icon_frame_px`, `launch_animation_enabled` и др.) в `./data/config/docks.cfg`.
