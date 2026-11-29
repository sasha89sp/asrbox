#![cfg_attr(not(windows), allow(dead_code))]

pub use asrbox_mod_dock::{
    cleanup_unused_shortcuts, localize_existing_docks, localize_shortcut_path,
    shortcuts_dir_for_config,
};
