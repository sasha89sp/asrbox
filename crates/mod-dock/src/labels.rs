use std::ffi::OsStr;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockLabelMode {
    #[default]
    IconsOnly,
    HoverTooltip,
    IconAndLabel,
    LabelsOnly,
}

impl DockLabelMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::IconsOnly => "icons",
            Self::HoverTooltip => "hover",
            Self::IconAndLabel => "icon_label",
            Self::LabelsOnly => "labels",
        }
    }

    pub fn from_str_value(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hover" => Self::HoverTooltip,
            "icon_label" => Self::IconAndLabel,
            "labels" => Self::LabelsOnly,
            _ => Self::IconsOnly,
        }
    }

    pub fn to_index(self) -> u8 {
        match self {
            Self::IconsOnly => 0,
            Self::HoverTooltip => 1,
            Self::IconAndLabel => 2,
            Self::LabelsOnly => 3,
        }
    }

    pub fn from_index(idx: u8) -> Self {
        match idx {
            1 => Self::HoverTooltip,
            2 => Self::IconAndLabel,
            3 => Self::LabelsOnly,
            _ => Self::IconsOnly,
        }
    }
}

pub fn default_label_for_path(path: &Path) -> String {
    path.file_stem()
        .or_else(|| path.file_name())
        .and_then(OsStr::to_str)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}
