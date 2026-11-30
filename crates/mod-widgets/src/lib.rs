pub mod date;
pub mod format;
pub mod ics;
pub mod ics_time;
pub mod notes_model;
pub mod notes_storage;
pub mod rrule;
pub mod rrule_parse;
pub mod storage;
pub mod sys_config;
pub mod weather_api;
pub mod weather_config;
pub mod weather_yandex;

pub use date::IcsDateTime;
pub use ics::{parse_ics_bytes, CalendarEvent, ParseOptions, ParsedCalendar};
pub use notes_model::{
    FolderNode, NoteDocument, NotesDb, NotesWidgetConfig, TaskItem, DEFAULT_NOTES_FONT_PX,
    MAX_NOTES_FONT_PX, MAX_NOTES_HEIGHT, MAX_NOTES_WIDTH, MIN_NOTES_FONT_PX, MIN_NOTES_HEIGHT,
    MIN_NOTES_WIDTH,
};
pub use notes_storage::{
    load_notes_config, load_notes_db, parse_notes_config, parse_notes_db, save_notes_config,
    save_notes_db, serialize_notes_config, serialize_notes_db,
};
pub use rrule::{expand_rrule, parse_rrule, ByDay, Freq, Rrule};
pub use storage::{
    cache_file_path, load_cached_ics, load_widget_config, parse_widget_config, rows_for_height,
    save_cached_ics, save_widget_config, serialize_widget_config, uncomment_calendar_sources,
    widget_height, CalendarSource, CalendarWidgetConfig, DateFormatMode, PeriodFilter,
    HEADER_HEIGHT,
};
pub use sys_config::{
    load_sysmon_config, parse_sysmon_config, save_sysmon_config, serialize_sysmon_config,
    SysMonitorConfig, MAX_REFRESH_MS, MAX_SYSMON_HEIGHT, MAX_SYSMON_WIDTH, MIN_REFRESH_MS,
    MIN_SYSMON_HEIGHT, MIN_SYSMON_WIDTH,
};
pub use weather_api::{
    build_forecast_url, build_geocode_url, parse_open_meteo_forecast, parse_open_meteo_geocode,
    wmo_description_ru, wmo_icon_kind, DailySlot, GeoMatch, HourlySlot, WeatherData,
    WeatherIconKind,
};
pub use weather_config::{
    load_weather_config, normalize_forecast_days, parse_weather_config, save_weather_config,
    serialize_weather_config, WeatherProvider, WeatherWidgetConfig, MAX_WEATHER_HEIGHT,
    MAX_WEATHER_WIDTH, MIN_WEATHER_HEIGHT, MIN_WEATHER_WIDTH, YANDEX_WEATHER_CRED_TARGET,
};
pub use weather_yandex::{
    build_yandex_forecast_url, parse_yandex_forecast, yandex_condition_to_wmo,
};
