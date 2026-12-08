use log::LevelFilter;
use serde::{Deserialize, Deserializer};
use std::collections::HashSet;
use std::str::FromStr;

use crate::logging;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(deserialize_with = "Settings::deserialize_log_level")]
    pub log_level: LevelFilter,
    pub fetch_package_dependencies: FetchPackageDependencies,
    #[serde(skip)]
    pub custom_dataflex_file_extensions: HashSet<String>,
}

#[derive(Debug, Deserialize, Default)]
pub enum FetchPackageDependencies {
    #[default]
    Auto,
    Always,
    Never,
}

static SETTINGS: std::sync::LazyLock<std::sync::RwLock<Settings>> =
    std::sync::LazyLock::new(|| std::sync::RwLock::new(Settings::new()));

impl Settings {
    pub fn new() -> Self {
        Self {
            log_level: LevelFilter::Info,
            fetch_package_dependencies: FetchPackageDependencies::Auto,
            custom_dataflex_file_extensions: HashSet::new(),
        }
    }

    pub fn get() -> impl std::ops::Deref<Target = Self> {
        SETTINGS.read().unwrap()
    }

    pub fn set(settings: Settings) {
        log::info!("settings = {:?}", settings);
        *SETTINGS.write().unwrap() = settings;
        logging::set_log_level_filter(Self::get().log_level);
    }

    pub fn is_dataflex_source_file(&self, path: &std::path::Path) -> bool {
        path.extension()
            .and_then(std::ffi::OsStr::to_str)
            .map(str::to_ascii_lowercase)
            .is_some_and(|extension| {
                matches!(
                    extension.as_str(),
                    "pkg"
                        | "vw"
                        | "wo"
                        | "sl"
                        | "dd"
                        | "src"
                        | "dg"
                        | "bp"
                        | "rv"
                        | "fd"
                        | "inc"
                        | "nui"
                        | "utl"
                ) || self.custom_dataflex_file_extensions.contains(&extension)
            })
    }

    fn deserialize_log_level<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<LevelFilter, D::Error> {
        let s = String::deserialize(deserializer)?;
        LevelFilter::from_str(&s).map_err(serde::de::Error::custom)
    }
}

impl std::default::Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_is_dataflex_source_file() {
        let mut settings = Settings::new();
        assert!(settings.is_dataflex_source_file(Path::new("foo.pkg")));
        assert!(settings.is_dataflex_source_file(Path::new("foo.VW")));
        assert!(!settings.is_dataflex_source_file(Path::new("foo.abc")));
        assert!(!settings.is_dataflex_source_file(Path::new("foo")));

        settings.custom_dataflex_file_extensions = HashSet::from([String::from("frm")]);
        assert!(settings.is_dataflex_source_file(Path::new("foo.frm")));
        assert!(settings.is_dataflex_source_file(Path::new("foo.FRM")));
        assert!(settings.is_dataflex_source_file(Path::new("foo.pkg")));
        assert!(!settings.is_dataflex_source_file(Path::new("foo.def")));
    }
}
