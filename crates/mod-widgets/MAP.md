# MAP: crates/mod-widgets

Модели данных, конфиги и парсеры виджетов рабочего стола (`WG-001..WG-024`): Google Календарь (`.ics` + `RRULE`), Системный монитор, Погода (Open-Meteo и гибридная Яндекс.Погода `3–7д`) и Заметки/Задачи (`description_only`, `font_size_px`). UI-слой перенесён в `crates/ui-slint`.
Зависит только от `crates/platform-api` (без `unsafe`, без сетевых/Win32-крейтов).

## Файлы

- `Cargo.toml` — манифест крейта `asrbox-mod-widgets`.
- `src/lib.rs` — публичные реэкспорты моделей, конфигов, парсеров и констант ID виджетов (`CALENDAR_WIDGET_ID..NOTES_WIDGET_ID`).
- `src/date.rs` — календарная арифметика (`IcsDateTime`, `days_from_civil`, `civil_from_days`, `days_in_month`, `weekday_mon0`).
- `src/rrule.rs` — движок развёртывания повторов `RRULE`.
- `src/rrule_parse.rs` — парсер строки `RRULE` (`parse_rrule`).
- `src/ics_time.rs` — парсинг дат/времени RFC 5545, часовые пояса, unescape и детектор `Busy`.
- `src/ics.rs` — потоковый построчный парсер RFC 5545 (`parse_ics_bytes`).
- `src/format.rs` — форматирование сроков, цвета индикаторов, подсказки и ссылки Google Calendar.
- `src/storage.rs` — загрузка/сохранение `widgets.cfg` и кэш `calendar_cache_<id>.ics`.
- `src/sys_config.rs` — загрузка/сохранение `sysmon.cfg`.
- `src/weather_config.rs` — загрузка/сохранение `weather.cfg` (провайдер `open_meteo`/`yandex`, город, координаты, горизонт `1/3/7` дней, интервал, размер, слой, прозрачность).
- `src/weather_api.rs` — URL-генератор и парсер JSON ответов Open-Meteo (geocoding + 7-дневный forecast) без сторонних крейтов.
- `src/weather_yandex.rs` — URL-генератор и парсер JSON ответов Яндекс.Погоды API v2 (`X-Yandex-Weather-Key` из Credential Manager) с маппингом условий в WMO.
- `src/notes_model.rs` — модель `NotesWidgetConfig` (`description_only`, `font_size_px`, видимые колонки), `NotesDb`, `FolderNode`, `NoteDocument`, `TaskItem`.
- `src/notes_storage.rs` — загрузка/сохранение `notes.cfg` и офлайн-базы `data/notes/notes_db.cfg`.
