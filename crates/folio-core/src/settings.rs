//! User settings persisted as TOML.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::Sort;

/// How the library is presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryView {
    /// Cover grid.
    #[default]
    Grid,
    /// Detailed list.
    List,
}

/// Persisted user settings. Unknown or missing keys fall back to defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Copy added files into Folio's library folder (otherwise reference them in place).
    pub copy_to_library: bool,
    /// Folder whose new files are imported automatically.
    pub watch_folder: Option<PathBuf>,
    /// Library sort order.
    pub sort: Sort,
    /// Grid or list presentation.
    pub view: LibraryView,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            copy_to_library: true,
            watch_folder: None,
            sort: Sort::default(),
            view: LibraryView::default(),
        }
    }
}

/// Errors loading or saving settings.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The file could not be read or written.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The file is not valid settings TOML.
    #[error("invalid settings file: {0}")]
    Parse(#[from] toml::de::Error),
    /// The settings could not be serialized.
    #[error("could not serialize settings: {0}")]
    Serialize(#[from] toml::ser::Error),
}

impl Settings {
    /// Loads settings; a missing file yields defaults.
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(toml::from_str(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Saves settings atomically (write to a temporary file, then rename).
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let s = Settings::load(&dir.path().join("nope.toml")).unwrap();
        assert_eq!(s, Settings::default());
        assert!(s.copy_to_library);
    }

    #[test]
    fn round_trips_and_tolerates_partial_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let s = Settings {
            copy_to_library: false,
            watch_folder: Some("/books".into()),
            sort: Sort::Author,
            view: LibraryView::List,
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);

        std::fs::write(&path, "view = \"list\"\n").unwrap();
        let partial = Settings::load(&path).unwrap();
        assert_eq!(partial.view, LibraryView::List);
        assert!(partial.copy_to_library);
    }
}
