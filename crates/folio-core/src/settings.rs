//! User settings persisted as TOML.

use std::collections::BTreeMap;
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

/// Page colors of the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReaderTheme {
    /// White by day, Night in dark mode.
    #[default]
    Auto,
    /// Black on white.
    White,
    /// Warm off-white paper.
    Paper,
    /// Brown on sepia.
    Sepia,
    /// Light text on gray.
    Gray,
    /// Soft light text on near-black.
    Night,
}

impl ReaderTheme {
    /// All themes, in picker order.
    pub const ALL: [ReaderTheme; 6] = [
        ReaderTheme::Auto,
        ReaderTheme::White,
        ReaderTheme::Paper,
        ReaderTheme::Sepia,
        ReaderTheme::Gray,
        ReaderTheme::Night,
    ];

    /// Picker label.
    pub const fn label(self) -> &'static str {
        match self {
            ReaderTheme::Auto => "Auto",
            ReaderTheme::White => "White",
            ReaderTheme::Paper => "Paper",
            ReaderTheme::Sepia => "Sepia",
            ReaderTheme::Gray => "Gray",
            ReaderTheme::Night => "Night",
        }
    }
}

/// How pages are presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadingMode {
    /// Turn pages.
    #[default]
    Paged,
    /// Scroll continuously.
    Scroll,
}

/// How the pages of a PDF are arranged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PdfLayout {
    /// All pages below each other.
    #[default]
    Continuous,
    /// One page at a time.
    Single,
    /// Two pages side by side, the first one on its own like a cover.
    Double,
}

/// Reader typography and layout preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)] // independent on/off preferences
pub struct ReaderSettings {
    /// Page colors.
    pub theme: ReaderTheme,
    /// Font family name; empty for the default serif.
    pub font: String,
    /// Base font size in points.
    pub font_size: f32,
    /// Line height as a multiple of the font size.
    pub line_spacing: f32,
    /// Justify body text.
    pub justify: bool,
    /// Paged or scrolling.
    pub mode: ReadingMode,
    /// Show two pages side by side when the window is wide enough.
    pub two_pages: bool,
    /// In scrolling view, scroll through the whole book rather than one section
    /// at a time.
    pub continuous: bool,
    /// Let the text column fill the window instead of stopping at a comfortable
    /// reading width.
    pub fit_width: bool,
    /// Arrangement of PDF pages.
    pub pdf_layout: PdfLayout,
    /// Arrangement of comic pages.
    pub comic_layout: PdfLayout,
    /// Read Aloud preferences.
    pub speech: SpeechSettings,
}

impl ReaderSettings {
    /// Smallest and largest font sizes offered.
    pub const FONT_SIZES: std::ops::RangeInclusive<f32> = 12.0..=40.0;
}

impl Default for ReaderSettings {
    fn default() -> Self {
        Self {
            theme: ReaderTheme::Auto,
            font: String::new(),
            font_size: 19.0,
            line_spacing: 1.45,
            justify: true,
            mode: ReadingMode::Paged,
            two_pages: true,
            continuous: true,
            fit_width: false,
            pdf_layout: PdfLayout::default(),
            comic_layout: PdfLayout::Single,
            speech: SpeechSettings::default(),
        }
    }
}

/// Read Aloud preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechSettings {
    /// How fast to speak; 1 is normal.
    pub speed: f32,
    /// Loudness from 0 to 1.
    pub volume: f32,
    /// The chosen voice for each language, by the engine's id.
    pub voices: BTreeMap<String, String>,
}

impl SpeechSettings {
    /// Offered speeds.
    pub const SPEEDS: [f32; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            speed: 1.0,
            volume: 1.0,
            voices: BTreeMap::new(),
        }
    }
}

/// Reading goals shown on Home.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Goals {
    /// Whether Home shows goals and streaks.
    pub show: bool,
    /// Minutes to read each day.
    pub daily_minutes: u32,
    /// Books to finish each year.
    pub yearly_books: u32,
}

impl Goals {
    /// Offered range of daily minutes.
    pub const MINUTES: std::ops::RangeInclusive<u32> = 5..=240;
    /// Offered range of yearly books.
    pub const BOOKS: std::ops::RangeInclusive<u32> = 1..=200;
}

impl Default for Goals {
    fn default() -> Self {
        Self {
            show: true,
            daily_minutes: 20,
            yearly_books: 12,
        }
    }
}

/// Look Up preferences.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookUpSettings {
    /// The folders of the added dictionaries, in the order they are searched.
    pub dictionaries: Vec<String>,
}

/// Audiobook preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    /// Loudness from 0 to 1.
    pub volume: f32,
    /// Seconds to skip forward and back.
    pub skip: u32,
}

impl AudioSettings {
    /// Offered lengths of a skip.
    pub const SKIPS: [u32; 2] = [15, 30];
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            volume: 1.0,
            skip: 15,
        }
    }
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
    /// Reader preferences.
    pub reader: ReaderSettings,
    /// Reading goals.
    pub goals: Goals,
    /// Audiobook preferences.
    pub audio: AudioSettings,
    /// Dictionaries for Look Up.
    pub look_up: LookUpSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            copy_to_library: true,
            watch_folder: None,
            sort: Sort::default(),
            view: LibraryView::default(),
            reader: ReaderSettings::default(),
            goals: Goals::default(),
            audio: AudioSettings::default(),
            look_up: LookUpSettings::default(),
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
            reader: ReaderSettings {
                theme: ReaderTheme::Sepia,
                font: "Charter".into(),
                mode: ReadingMode::Scroll,
                speech: SpeechSettings {
                    speed: 1.25,
                    voices: BTreeMap::from([("en".into(), "Samantha".into())]),
                    ..SpeechSettings::default()
                },
                ..ReaderSettings::default()
            },
            goals: Goals {
                show: false,
                daily_minutes: 45,
                yearly_books: 30,
            },
            audio: AudioSettings {
                volume: 0.5,
                skip: 30,
            },
            look_up: LookUpSettings {
                dictionaries: vec!["WordNet".into(), "Wiktionary-2".into()],
            },
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);

        std::fs::write(&path, "view = \"list\"\n[reader]\nfont_size = 24.0\n").unwrap();
        let partial = Settings::load(&path).unwrap();
        assert_eq!(partial.view, LibraryView::List);
        assert_eq!(partial.reader.font_size, 24.0);
        assert!(partial.reader.justify);
        // Settings saved before continuous scrolling existed turn it on.
        assert!(partial.reader.continuous);
        assert!(!partial.reader.fit_width);
        assert_eq!(partial.reader.pdf_layout, PdfLayout::Continuous);
        assert_eq!(partial.goals, Goals::default());
        assert_eq!(partial.audio, AudioSettings::default());
        assert!(partial.copy_to_library);
    }
}
