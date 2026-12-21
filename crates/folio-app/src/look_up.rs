//! The dictionaries Look Up uses: listed in Settings, opened in the background the
//! first time a word is looked up, and kept open until the list changes.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use folio_core::dictionaries;
use folio_core::{AppPaths, LookUpSettings};
use folio_formats::stardict::{self, Dictionary};

use crate::reader::look_up::Found;

/// A dictionary as Settings lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub folder: String,
    pub name: String,
    /// How many words it defines, if its files are there.
    pub words: Option<usize>,
}

#[derive(Debug, Default)]
struct Open {
    folders: Vec<String>,
    dictionaries: Arc<Vec<Dictionary>>,
}

/// The added dictionaries.
#[derive(Debug, Default)]
pub struct Dictionaries {
    open: Arc<Mutex<Open>>,
    pub rows: Vec<Row>,
}

impl Dictionaries {
    /// Reads the names of the dictionaries in the settings, for Settings to show.
    pub fn refresh(&mut self, settings: &LookUpSettings, paths: &AppPaths) {
        self.rows = settings
            .dictionaries
            .iter()
            .map(|folder| {
                let ifo = dictionaries::find(folder, paths).map(|d| d.ifo);
                let (name, words) = ifo.as_deref().map(describe).unwrap_or_default();
                Row {
                    folder: folder.clone(),
                    name: name.unwrap_or_else(|| format!("{folder} (missing)")),
                    words,
                }
            })
            .collect();
    }

    /// Looks `asked` up in the dictionaries of the settings, opening them if needed.
    pub fn look_up(
        &self,
        settings: &LookUpSettings,
        paths: &AppPaths,
        asked: String,
    ) -> impl Future<Output = Found> + Send + 'static {
        let open = Arc::clone(&self.open);
        let folders = settings.dictionaries.clone();
        let paths = paths.clone();
        crate::app::blocking(move || {
            let dictionaries = {
                let mut open = open.lock().unwrap_or_else(PoisonError::into_inner);
                if open.folders != folders {
                    open.dictionaries = Arc::new(
                        folders
                            .iter()
                            .filter_map(|folder| dictionaries::find(folder, &paths))
                            .filter_map(|installed| match Dictionary::open(&installed.ifo) {
                                Ok(dictionary) => Some(dictionary),
                                Err(error) => {
                                    tracing::warn!(%error, folder = installed.folder, "dictionary unusable");
                                    None
                                }
                            })
                            .collect(),
                    );
                    open.folders.clone_from(&folders);
                }
                Arc::clone(&open.dictionaries)
            };
            Found {
                definitions: stardict::look_up(&dictionaries, &asked),
                dictionaries: dictionaries.len(),
            }
        })
    }
}

/// A dictionary's name and number of words, from its `.ifo` file.
fn describe(ifo: &Path) -> (Option<String>, Option<usize>) {
    let Ok(ifo_text) = std::fs::read_to_string(ifo) else {
        return (None, None);
    };
    let field = |name: &str| {
        ifo_text
            .lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == name)
            .map(|(_, v)| v.trim().to_owned())
    };
    (
        field("bookname"),
        field("wordcount").and_then(|w| w.parse().ok()),
    )
}
