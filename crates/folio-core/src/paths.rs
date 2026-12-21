//! Where Folio keeps its data on each platform.

use std::io;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;

/// Locations of Folio's database, managed library files, covers and settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    /// Root of application data.
    pub data_dir: PathBuf,
    /// Settings directory.
    pub config_dir: PathBuf,
}

impl AppPaths {
    /// The standard per-user locations:
    /// - macOS: `~/Library/Application Support/Folio`
    /// - Windows: `%APPDATA%\Folio`
    /// - Linux: `$XDG_DATA_HOME/folio` and `$XDG_CONFIG_HOME/folio`
    pub fn standard() -> io::Result<Self> {
        let dirs = ProjectDirs::from("", "", "Folio")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
        Ok(Self {
            data_dir: dirs.data_dir().to_path_buf(),
            config_dir: dirs.config_dir().to_path_buf(),
        })
    }

    /// Keeps everything under one root directory (tests, portable installs).
    pub fn rooted(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            data_dir: root.join("data"),
            config_dir: root.join("config"),
        }
    }

    /// The SQLite library database.
    pub fn database(&self) -> PathBuf {
        self.data_dir.join("library.sqlite3")
    }

    /// Folder holding books copied into the library.
    pub fn library_dir(&self) -> PathBuf {
        self.data_dir.join("Books")
    }

    /// Folder holding cover thumbnails.
    pub fn covers_dir(&self) -> PathBuf {
        self.data_dir.join("Covers")
    }

    /// Folder holding added dictionaries, one folder each.
    pub fn dictionaries_dir(&self) -> PathBuf {
        self.data_dir.join("Dictionaries")
    }

    /// The settings file.
    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.toml")
    }

    /// Creates every directory that does not exist yet.
    pub fn ensure(&self) -> io::Result<()> {
        for dir in [
            &self.data_dir,
            &self.config_dir,
            &self.library_dir(),
            &self.covers_dir(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}
