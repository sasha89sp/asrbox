use std::path::PathBuf;

use asrbox_mod_about::{build_about_text, changelog_text, AppPaths};
use asrbox_mod_backup::crypto::winzip_aes256_encrypt;
use asrbox_mod_backup::{
    parse_backup_config, parse_github_config, serialize_backup_config, serialize_github_config,
    validate_github_branch, validate_github_repo, BackupConfig, GitHubBackupConfig,
};
use asrbox_mod_debug::{DebugHub, LogLevel};
use asrbox_mod_settings::{BrowserTab, SettingsTab, SliderKind};
use asrbox_mod_webdav::{
    base64_encode, parse_propfind_xml, parse_sync_config, parse_webdav_store,
    serialize_sync_config, serialize_webdav_store, validate_https_url, FileSyncConfig,
    SyncInterval, SyncItem, WebDavProvider,
};
use asrbox_platform_api::{AppLanguage, LocalDateTime, ProcessMetrics};

pub fn selftest_settings() -> Result<(), String> {
    if SettingsTab::ALL.len() != 4 {
        return Err("settings tab count mismatch".to_owned());
    }
    for tab in SettingsTab::ALL {
        if tab.label(AppLanguage::Ru).is_empty() || tab.label(AppLanguage::En).is_empty() {
            return Err(format!("empty settings tab label for {tab:?}"));
        }
    }
    if BrowserTab::Main.closable() || !BrowserTab::Diagnostics.closable() {
        return Err("browser tab closable state mismatch".to_owned());
    }
    let (min_op, max_op) = SliderKind::NotesOpacity.range();
    if min_op >= max_op {
        return Err("slider range selftest failed".to_owned());
    }
    if changelog_text().trim().is_empty() {
        return Err("changelog text is empty".to_owned());
    }
    Ok(())
}

pub fn selftest_backup_and_webdav() -> Result<(), String> {
    let bcfg = BackupConfig {
        auto_upload_cloud: true,
        encrypt_zip: true,
        target_server_ids: vec!["srv-1".to_owned()],
        last_backup_file: "asrbox-settings-20261123-120000.zip".to_owned(),
        last_backup_time: "23.11.2026 12:00".to_owned(),
        last_cloud_status: "OK".to_owned(),
    };
    if parse_backup_config(&serialize_backup_config(&bcfg)) != bcfg {
        return Err("backup config roundtrip mismatch".to_owned());
    }
    let gh = GitHubBackupConfig {
        repo: "sasha89sp/asrbox".to_owned(),
        branch: "main".to_owned(),
        include_in_backup: true,
        last_status: "OK".to_owned(),
    };
    if parse_github_config(&serialize_github_config(&gh)) != gh {
        return Err("github_backup.cfg roundtrip mismatch".to_owned());
    }
    validate_github_repo(&gh.repo)?;
    validate_github_branch(&gh.branch)?;
    let enc = winzip_aes256_encrypt(b"selftest-pwd", [7u8; 16], b"asrbox-aes256-payload");
    if enc.ciphertext == b"asrbox-aes256-payload" || enc.auth_code == [0u8; 10] {
        return Err("winzip aes256 selftest failed".to_owned());
    }
    let v1 =
        "settings_version=1\nprovider=mailru\nusername=test@mail.ru\nremote_dir=/asrbox-backups\n";
    let store = parse_webdav_store(v1);
    if store.servers.len() != 1 || store.servers[0].provider != WebDavProvider::MailRu {
        return Err("webdav v1 migration mismatch".to_owned());
    }
    if parse_webdav_store(&serialize_webdav_store(&store)) != store {
        return Err("webdav v2 store roundtrip mismatch".to_owned());
    }
    validate_https_url(&store.servers[0].effective_url())?;
    let xml = "<d:multistatus><d:response><d:href>/Backups/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response></d:multistatus>";
    if parse_propfind_xml(xml, "", "/").len() != 1 {
        return Err("webdav propfind selftest failed".to_owned());
    }
    let scfg = FileSyncConfig {
        items: vec![SyncItem {
            path: "C:\\Docs".to_owned(),
            is_dir: true,
        }],
        target_server_ids: vec!["srv-1".to_owned()],
        interval: SyncInterval::Min30,
        last_sync_time: String::new(),
        last_sync_status: String::new(),
    };
    if parse_sync_config(&serialize_sync_config(&scfg)) != scfg {
        return Err("sync.cfg roundtrip mismatch".to_owned());
    }
    if base64_encode(b"asrbox:ok") != "YXNyYm94Om9r" {
        return Err("webdav base64 selftest failed".to_owned());
    }
    Ok(())
}

pub fn selftest_debug_and_about(app_version: &str) -> Result<(), String> {
    let mut hub = DebugHub::new(PathBuf::from("data/logs"));
    let now = LocalDateTime {
        year: 2026,
        month: 11,
        day: 23,
        hour: 12,
        minute: 0,
        second: 0,
        utc_offset_min: 180,
    };
    hub.log(
        now,
        LogLevel::Info,
        "http",
        "GET https://example.com/private-secret999/basic.ics",
    );
    let report = hub.build_report(
        app_version,
        &PathBuf::from("data"),
        ProcessMetrics::default(),
    );
    if !report.contains("private-***") || report.contains("secret999") {
        return Err("debug secret redaction selftest failed".to_owned());
    }
    let paths = AppPaths::from_exe_and_data(PathBuf::from("asrbox.exe"), PathBuf::from("data"));
    let about = build_about_text(app_version, &paths);
    if !about.contains(app_version) || !about.contains("ПОРТАТИВНАЯ СБОРКА") {
        return Err("about module selftest failed".to_owned());
    }
    Ok(())
}
