use std::collections::HashSet;

use asrbox_platform_api::AppLanguage;

use crate::i18n::tr;
use crate::ui_state_store::{
    default_expanded_sections, load_expanded_sections, save_expanded_sections,
};
use crate::{BrowserTab, SettingsTab, SliderKind};

#[test]
fn settings_tabs_and_browser_tabs_have_localized_labels() {
    assert_eq!(SettingsTab::ALL.len(), 4);
    for tab in SettingsTab::ALL {
        assert!(!tab.label(AppLanguage::Ru).is_empty());
        assert!(!tab.label(AppLanguage::En).is_empty());
        assert!(!tab.icon().is_empty());
    }
    assert!(!BrowserTab::Main.closable());
    assert!(BrowserTab::Diagnostics.closable());
    assert!(BrowserTab::VersionHistory.closable());
    let webdav = BrowserTab::WebDavBrowser {
        server_id: "srv-1".to_owned(),
        server_name: "Mail.ru".to_owned(),
    };
    assert!(webdav.closable());
    assert!(webdav.title(AppLanguage::Ru).contains("Mail.ru"));
    assert_eq!(tr(AppLanguage::Ru, "Да", "Yes"), "Да");
    assert_eq!(tr(AppLanguage::En, "Да", "Yes"), "Yes");
}

#[test]
fn slider_ranges_are_valid() {
    let kinds = [
        SliderKind::DockIconSize,
        SliderKind::DockOpacity,
        SliderKind::DockEdgeMargin,
        SliderKind::DockCornerRadius,
        SliderKind::CalendarOpacity,
        SliderKind::CalendarWidth,
        SliderKind::CalendarRows,
        SliderKind::SysMonitorOpacity,
        SliderKind::SysMonitorWidth,
        SliderKind::SysMonitorHeight,
        SliderKind::WeatherOpacity,
        SliderKind::WeatherWidth,
        SliderKind::WeatherHeight,
        SliderKind::NotesOpacity,
        SliderKind::OverlayOpacity,
        SliderKind::OverlayWidth,
        SliderKind::OverlayHeight,
    ];
    for kind in kinds {
        let (min, max) = kind.range();
        assert!(min < max, "invalid range for {kind:?}: ({min}, {max})");
    }
}

#[test]
fn ui_state_store_roundtrip() {
    let dir = std::env::temp_dir().join("asrbox_settings_ui_state_test");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("settings_ui.cfg");
    let mut sections: HashSet<String> = default_expanded_sections();
    sections.insert("backup_cloud".to_owned());
    let save_res = save_expanded_sections(&path, &sections);
    assert!(save_res.is_ok());
    let loaded = load_expanded_sections(&path);
    assert!(loaded.contains("backup_cloud"));
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}
