//! Application state, messages and update logic. Rendering lives in [`crate::view`].

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use folio_aqua::window::{TrafficLight, has_native_traffic_lights};
use folio_core::export::{self, Format};
use folio_core::import::{self, ImportReport};
use folio_core::{
    AppPaths, Book, BookId, Collection, CollectionId, Kind, Library, LibraryView, ReadingStats,
    Settings, Sort,
};
use iced::futures::channel::oneshot;
use iced::theme::Mode;
use iced::window::raw_window_handle::{HandleError, RawWindowHandle};
use iced::{Subscription, Task, Theme, keyboard, system, window};

use crate::clock::{self, Clock};
use crate::player::{self, Listening, media::Media};
use crate::reader::aloud::{AloudMessage, Speech};
use crate::reader::{self, Edit, Reader};
use crate::section::Section;
use crate::speech;
use crate::watch;

/// Id of the sidebar search field, for keyboard focus.
pub const SEARCH_ID: &str = "library-search";
/// Id of the collection name field.
pub const COLLECTION_NAME_ID: &str = "collection-name";

/// How long a toast stays visible.
const TOAST_DURATION: Duration = Duration::from_secs(4);
/// Files dropped within this window are imported as one batch.
const DROP_BATCH_WINDOW: Duration = Duration::from_millis(250);
/// Supported extensions offered by the file dialog.
const EXTENSIONS: [&str; 11] = [
    "epub", "pdf", "m4b", "m4a", "mp3", "flac", "ogg", "oga", "opus", "cbz", "txt",
];

/// A floating pull-down menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Sort,
    Add,
}

/// A modal sheet.
#[derive(Debug, Clone, PartialEq)]
pub enum Sheet {
    /// "Get Info" for a book.
    Info {
        book: Box<Book>,
        collections: HashSet<CollectionId>,
        confirm_remove: bool,
        /// Highlights, notes and bookmarks in the book.
        notes: usize,
    },
    /// Create (`id: None`) or edit a collection.
    Collection {
        id: Option<CollectionId>,
        name: String,
    },
    /// Library settings.
    Settings,
    /// Reading goals.
    Goals,
}

/// Application state.
#[derive(Debug)]
pub struct Folio {
    pub(crate) paths: AppPaths,
    pub(crate) library: Result<Library, String>,
    pub(crate) settings: Settings,
    pub(crate) appearance: Mode,
    pub(crate) section: Section,
    pub(crate) search: String,
    pub(crate) books: Vec<Book>,
    /// Opened, unfinished books for Home.
    pub(crate) continue_reading: Vec<Book>,
    /// Reading time, streaks and finished books for Home.
    pub(crate) stats: ReadingStats,
    clock: Clock,
    /// Pixel sizes of cover thumbnails, so covers keep their proportions.
    pub(crate) cover_sizes: std::collections::HashMap<std::path::PathBuf, (u32, u32)>,
    pub(crate) collections: Vec<Collection>,
    pub(crate) menu: Option<Menu>,
    pub(crate) sheet: Option<Sheet>,
    pub(crate) importing: usize,
    pub(crate) pending_drops: Vec<PathBuf>,
    pub(crate) toast: Option<(u64, String)>,
    toast_counter: u64,
    pub(crate) file_hover: bool,
    pub(crate) window_focused: bool,
    /// The library window, while open.
    pub(crate) main_window: Option<window::Id>,
    /// Open reader windows.
    pub(crate) readers: BTreeMap<window::Id, Reader>,
    /// The window with keyboard focus.
    focused: Option<window::Id>,
    /// The audiobook that is loaded; only one plays at a time.
    pub(crate) listening: Option<Listening>,
    /// The player window, while open.
    player_window: Option<window::Id>,
    media: Media,
    /// The dictionaries Look Up uses.
    pub(crate) dictionaries: crate::look_up::Dictionaries,
    /// The reader that reads aloud now; only one does at a time.
    aloud: Option<window::Id>,
    aloud_clock: Clock,
    /// Tells what is spoken now from what was before.
    speech_ticket: u64,
}

/// Application messages.
#[derive(Debug, Clone)]
pub enum Message {
    // Window & system
    AppearanceChanged(Mode),
    WindowFocusChanged(window::Id, bool),
    WindowResized(window::Id, iced::Size),
    WindowClosed(window::Id),
    /// Screen pixels per logical pixel of a window.
    PixelRatio(window::Id, f32),
    /// Titles, authors and covers read for PDFs already in the library.
    Described(Vec<Book>),
    Key(keyboard::Event),
    /// Escape was pressed in a text field, which keeps the key to itself.
    EscapeInField,
    DragWindow,
    ToggleMaximize,
    TrafficLight(TrafficLight),
    Resize(window::Direction),
    FileHovered,
    FileHoverLeft,
    FileDropped(PathBuf),
    // Navigation
    SectionSelected(Section),
    SearchChanged(String),
    FocusSearch,
    LibraryViewSelected(LibraryView),
    ToggleMenu(Menu),
    SortSelected(Sort),
    Dismiss,
    // Import
    AddFiles,
    AddFolder,
    PathsChosen(Vec<PathBuf>),
    FlushDrops,
    WatchedFiles(Vec<PathBuf>),
    /// An import batch finished; `quiet` suppresses duplicate-only notices (watch folder).
    ImportFinished(Arc<ImportReport>, bool),
    ToastExpired(u64),
    // Reading
    OpenBook(BookId),
    Reader(window::Id, reader::Message),
    Player(player::Message),
    /// The handle of a window for the system's media controls.
    MediaWindow(Option<isize>),
    /// Time to record reading time.
    ReadingTick,
    Speech(speech::Event),
    ExportNotes(BookId, Format),
    /// Notes were exported, or why not; `None` when cancelled.
    NotesExported(Option<Result<usize, String>>),
    // Goals
    OpenGoals,
    SetShowGoals(bool),
    SetDailyMinutes(u32),
    SetYearlyBooks(u32),
    // Book info
    ShowInfo(BookId),
    SetWantToRead(bool),
    SetFinished(bool),
    SetInCollection(CollectionId, bool),
    RequestRemove(bool),
    ConfirmRemove,
    // Collections
    NewCollection,
    EditCollection(CollectionId),
    CollectionNameChanged(String),
    SaveCollection,
    DeleteCollection(CollectionId),
    // Settings
    OpenSettings,
    SetCopyToLibrary(bool),
    SetSkip(u32),
    ChooseWatchFolder,
    WatchFolderChosen(Option<PathBuf>),
    ClearWatchFolder,
    AddDictionary,
    DictionaryChosen(Option<PathBuf>),
    /// The folders of the dictionaries added, or why none was.
    DictionaryAdded(Result<Vec<String>, String>),
    /// Moves the dictionary at an index up (`true`) or down the list.
    MoveDictionary(usize, bool),
    RemoveDictionary(usize),
}

/// Whether the window uses a translucent, blurred backdrop behind the sidebar.
pub const fn translucent() -> bool {
    cfg!(target_os = "macos")
}

/// The main window settings for this platform.
pub fn window_settings() -> window::Settings {
    window::Settings {
        size: iced::Size::new(1120.0, 720.0),
        min_size: Some(iced::Size::new(760.0, 480.0)),
        decorations: has_native_traffic_lights(),
        transparent: translucent(),
        blur: translucent(),
        #[cfg(target_os = "macos")]
        platform_specific: window::settings::PlatformSpecific {
            title_hidden: true,
            titlebar_transparent: true,
            fullsize_content_view: true,
        },
        ..window::Settings::default()
    }
}

/// Runs blocking work on its own thread and resolves with its result.
pub(crate) fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = T> + Send + 'static {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    async move { rx.await.expect("worker thread finished without a result") }
}

impl Folio {
    /// Opens the library and settings, then asks the OS for its appearance.
    ///
    /// `FOLIO_DATA_DIR` keeps all data under one folder instead of the
    /// standard per-user locations (development and portable installs).
    pub fn new() -> (Self, Task<Message>) {
        let paths = match std::env::var_os("FOLIO_DATA_DIR") {
            Some(dir) => AppPaths::rooted(dir),
            None => AppPaths::standard().unwrap_or_else(|_| AppPaths::rooted(".folio")),
        };
        tracing::info!(data = %paths.data_dir.display(), "library location");
        Self::with_paths(paths)
    }

    /// Creates the state for a given data location.
    pub fn with_paths(paths: AppPaths) -> (Self, Task<Message>) {
        let settings = Settings::load(&paths.settings_file()).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "settings unreadable, using defaults");
            Settings::default()
        });
        let library = paths
            .ensure()
            .map_err(|e| e.to_string())
            .and_then(|()| Library::open(&paths.database()).map_err(|e| e.to_string()));
        if let Err(e) = &library {
            tracing::error!(error = %e, "cannot open library");
        }

        let mut app = Self {
            paths,
            library,
            settings,
            appearance: Mode::None,
            section: Section::default(),
            search: String::new(),
            books: Vec::new(),
            continue_reading: Vec::new(),
            stats: ReadingStats::default(),
            clock: Clock::default(),
            cover_sizes: std::collections::HashMap::new(),
            collections: Vec::new(),
            menu: None,
            sheet: None,
            importing: 0,
            pending_drops: Vec::new(),
            toast: None,
            toast_counter: 0,
            file_hover: false,
            window_focused: true,
            main_window: None,
            readers: BTreeMap::new(),
            focused: None,
            listening: None,
            player_window: None,
            media: Media::default(),
            dictionaries: crate::look_up::Dictionaries::default(),
            aloud: None,
            aloud_clock: Clock::default(),
            speech_ticket: 0,
        };
        app.reload();

        let describe = app.describe_pdfs();
        let (main, open) = window::open(window_settings());
        app.main_window = Some(main);
        app.focused = Some(main);
        (
            app,
            Task::batch([
                open.discard(),
                system::theme().map(Message::AppearanceChanged),
                describe,
            ]),
        )
    }

    /// Reads titles and covers of PDFs that were added before Folio could.
    fn describe_pdfs(&self) -> Task<Message> {
        let waiting = match &self.library {
            Ok(library) => library.undescribed_pdfs().unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        if waiting.is_empty() {
            return Task::none();
        }
        let paths = self.paths.clone();
        Task::perform(
            blocking(move || {
                waiting
                    .into_iter()
                    .filter_map(|book| import::describe(book, &paths))
                    .collect()
            }),
            Message::Described,
        )
    }

    /// Window title.
    pub fn title(&self, id: window::Id) -> String {
        if let Some(listening) = self.player(id) {
            return listening.book.title.clone();
        }
        match self.readers.get(&id) {
            Some(reader) => reader.title(),
            None => format!("Folio — {}", self.section_title()),
        }
    }

    /// The toolbar / window title of the current section.
    pub fn section_title(&self) -> &str {
        match self.section {
            Section::Collection(id) => self
                .collections
                .iter()
                .find(|c| c.id == id)
                .map_or("Collection", |c| c.name.as_str()),
            section => section.title(),
        }
    }

    /// The theme of a window: reader windows follow their page colors.
    pub fn theme(&self, id: window::Id) -> Theme {
        if self.readers.contains_key(&id) {
            let colors = reader::palette(self.settings.reader.theme, self.is_dark());
            return folio_aqua::theme::theme(if colors.dark { Mode::Dark } else { Mode::Light });
        }
        folio_aqua::theme::theme(self.appearance)
    }

    /// The audiobook, if a window is the player.
    pub(crate) fn player(&self, id: window::Id) -> Option<&Listening> {
        self.listening
            .as_ref()
            .filter(|_| self.player_window == Some(id))
    }

    /// Whether the system appearance is dark.
    pub fn is_dark(&self) -> bool {
        self.appearance == Mode::Dark
    }

    /// Re-reads books and collections for the current section, sort and search.
    fn reload(&mut self) {
        let Ok(library) = &self.library else { return };
        let result = library.collections().and_then(|collections| {
            self.collections = collections;
            let sort = if self.section == Section::Home {
                Sort::Recent
            } else {
                self.settings.sort
            };
            library.books(self.section.filter(), sort, &self.search)
        });
        match result {
            Ok(books) => self.books = books,
            Err(e) => tracing::error!(error = %e, "library query failed"),
        }
        self.continue_reading = if self.section == Section::Home && self.search.trim().is_empty() {
            library.continue_reading(12).unwrap_or_default()
        } else {
            Vec::new()
        };
        self.reload_stats();
        for path in self
            .books
            .iter()
            .chain(&self.continue_reading)
            .filter_map(|book| book.cover.as_ref())
        {
            if !self.cover_sizes.contains_key(path)
                && let Ok(size) = image::image_dimensions(path)
            {
                self.cover_sizes.insert(path.clone(), size);
            }
        }
        // A deleted collection cannot stay selected.
        if let Section::Collection(id) = self.section
            && !self.collections.iter().any(|c| c.id == id)
        {
            self.section = Section::All;
            self.reload();
        }
    }

    fn reload_stats(&mut self) {
        if self.section == Section::Home
            && let Ok(library) = &self.library
        {
            match library.reading_stats(time::OffsetDateTime::now_utc()) {
                Ok(stats) => self.stats = stats,
                Err(e) => tracing::error!(error = %e, "reading statistics failed"),
            }
        }
    }

    /// Stores time read in the reader window in front.
    fn record_reading(&mut self, seconds: u32) {
        // Minutes spent reading and listening at once count once.
        let listening = self.listening.as_ref().is_some_and(Listening::is_playing);
        if seconds > 0
            && !listening
            && self.aloud.is_none()
            && let Some(reader) = self.focused.and_then(|id| self.readers.get(&id))
            && let Ok(library) = &self.library
        {
            let now = time::OffsetDateTime::now_utc();
            if let Err(e) = library.add_reading(reader.book.id, now, seconds) {
                tracing::warn!(error = %e, "could not record reading time");
            }
        }
    }

    fn save_settings(&self) {
        if let Err(e) = self.settings.save(&self.paths.settings_file()) {
            tracing::warn!(error = %e, "could not save settings");
        }
    }

    fn show_toast(&mut self, message: String) -> Task<Message> {
        self.toast_counter += 1;
        let id = self.toast_counter;
        self.toast = Some((id, message));
        Task::perform(blocking(|| std::thread::sleep(TOAST_DURATION)), move |()| {
            Message::ToastExpired(id)
        })
    }

    fn start_import(&mut self, inputs: Vec<PathBuf>, quiet: bool) -> Task<Message> {
        let Ok(library) = &self.library else {
            return Task::none();
        };
        let known = library.hashes().unwrap_or_default();
        let paths = self.paths.clone();
        let copy = self.settings.copy_to_library;
        self.importing += 1;
        Task::perform(
            blocking(move || import::import(&inputs, &known, &paths, copy)),
            move |report| Message::ImportFinished(Arc::new(report), quiet),
        )
    }

    /// Inserts imported books and returns the report of what was actually added.
    ///
    /// Concurrent batches can import the same file; the loser's insert fails as a
    /// duplicate, its copied files are deleted and it is reported as a duplicate.
    fn insert_imported(&self, report: &ImportReport) -> ImportReport {
        let mut outcome = ImportReport {
            books: Vec::new(),
            audio: std::collections::HashMap::new(),
            duplicates: report.duplicates.clone(),
            failures: report.failures.clone(),
        };
        let Ok(library) = &self.library else {
            return outcome;
        };
        for book in &report.books {
            let added = match report.audio.get(&book.id) {
                Some(audio) => library.insert_audiobook(book, audio),
                None => library.insert(book),
            };
            match added {
                Ok(()) => outcome.books.push(book.clone()),
                Err(e) => {
                    import::delete_owned_files(book, &self.paths);
                    if matches!(e, folio_core::DbError::Duplicate) {
                        outcome.duplicates.push(book.path.clone());
                    } else {
                        tracing::warn!(title = %book.title, error = %e, "not added");
                        outcome.failures.push((book.path.clone(), e.to_string()));
                    }
                }
            }
        }
        for (path, reason) in &outcome.failures {
            tracing::warn!(path = %path.display(), %reason, "import failed");
        }
        outcome
    }

    /// Applies a change to the library, then refreshes the visible data.
    fn mutate(&mut self, change: impl FnOnce(&Library) -> Result<(), folio_core::DbError>) {
        if let Ok(library) = &self.library
            && let Err(e) = change(library)
        {
            tracing::error!(error = %e, "library update failed");
        }
        self.reload();
    }

    fn refresh_info_sheet(&mut self) {
        let Ok(library) = &self.library else { return };
        if let Some(Sheet::Info {
            book, collections, ..
        }) = &mut self.sheet
        {
            if let Ok(Some(fresh)) = library.book(book.id) {
                **book = fresh;
            }
            if let Ok(fresh) = library.collections_of(book.id) {
                *collections = fresh;
            }
        }
    }

    fn info_book_id(&self) -> Option<BookId> {
        match &self.sheet {
            Some(Sheet::Info { book, .. }) => Some(book.id),
            _ => None,
        }
    }

    /// Handles a message.
    #[allow(clippy::too_many_lines)]
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AppearanceChanged(mode) => self.appearance = mode,
            Message::WindowFocusChanged(id, focused) => {
                if focused != (self.focused == Some(id)) {
                    let seconds = self.clock.stop(Instant::now());
                    self.record_reading(seconds);
                    self.reload_stats();
                }
                if focused {
                    self.focused = Some(id);
                    if self.readers.contains_key(&id) {
                        self.clock.start(Instant::now());
                    }
                } else if self.focused == Some(id) {
                    self.focused = None;
                }
                if Some(id) == self.main_window {
                    self.window_focused = focused;
                } else if Some(id) == self.player_window {
                    if let Some(listening) = &mut self.listening {
                        listening.focused = focused;
                    }
                } else if let Some(reader) = self.readers.get_mut(&id) {
                    reader.focused = focused;
                }
            }
            Message::WindowResized(id, size) => {
                return self.reader_update(id, reader::Message::Resized(size));
            }
            Message::PixelRatio(id, ratio) => {
                let message = reader::Message::Pdf(reader::pdf::PdfMessage::PixelRatio(ratio));
                return self.reader_update(id, message);
            }
            Message::Described(books) => {
                self.mutate(|l| books.iter().try_for_each(|book| l.set_description(book)));
            }
            Message::WindowClosed(id) => {
                if Some(id) == self.main_window {
                    self.main_window = None;
                }
                if self.focused == Some(id) {
                    let seconds = self.clock.stop(Instant::now());
                    self.record_reading(seconds);
                    self.focused = None;
                }
                if self.aloud == Some(id) {
                    self.silence();
                }
                if let Some(reader) = self.readers.remove(&id) {
                    self.save_position(&reader);
                    self.reload();
                }
                if self.player_window == Some(id) {
                    self.player_window = None;
                    self.save_listening();
                    self.reload();
                }
                let last = self.main_window.or(self.player_window);
                if last.or(self.readers.keys().next().copied()).is_none() {
                    self.stop_listening();
                    return iced::exit();
                }
                // Windows ties its media controls to a window.
                if cfg!(windows) && self.media.is_connected() {
                    return self.connect_media();
                }
            }
            Message::Key(event) => {
                self.clock.activity(Instant::now());
                if let Some(id) = self.focused
                    && let Some(reader) = self.readers.get(&id)
                {
                    if let Some(message) = reader.shortcut(&event, &self.settings.reader) {
                        return self.reader_update(id, message);
                    }
                } else if self.focused.is_some() && self.focused == self.player_window {
                    if let Some(message) = player::shortcut(&event) {
                        return self.player_update(message);
                    }
                } else if let Some(message) = shortcut(event) {
                    return self.update(message);
                }
            }
            Message::EscapeInField => {
                if self.focused.is_some() && self.focused == self.player_window {
                    return self.player_update(player::Message::Dismiss);
                }
                if let Some(id) = self.focused
                    && let Some(message) = self.readers.get(&id).and_then(Reader::escape_typing)
                {
                    return self.reader_update(id, message);
                }
            }
            Message::DragWindow => return self.main(window::drag),
            Message::ToggleMaximize => return self.main(window::toggle_maximize),
            Message::TrafficLight(light) => {
                return self.main(move |id| match light {
                    TrafficLight::Close => window::close(id),
                    TrafficLight::Minimize => window::minimize(id, true),
                    TrafficLight::Zoom => window::toggle_maximize(id),
                });
            }
            Message::Resize(direction) => {
                return self.main(move |id| window::drag_resize(id, direction));
            }
            Message::OpenBook(id) => return self.open_book(id),
            Message::Reader(id, message) => return self.reader_update(id, message),
            Message::Player(message) => return self.player_update(message),
            Message::MediaWindow(handle) => {
                self.media.connect(handle);
                self.show_playing();
            }
            Message::FileHovered => self.file_hover = true,
            Message::FileHoverLeft => self.file_hover = false,
            Message::FileDropped(path) => {
                self.file_hover = false;
                let first = self.pending_drops.is_empty();
                self.pending_drops.push(path);
                if first {
                    return Task::perform(
                        blocking(|| std::thread::sleep(DROP_BATCH_WINDOW)),
                        |()| Message::FlushDrops,
                    );
                }
            }
            Message::FlushDrops => {
                let drops = std::mem::take(&mut self.pending_drops);
                if !drops.is_empty() {
                    return self.start_import(drops, false);
                }
            }

            Message::SectionSelected(section) => {
                self.section = section;
                self.menu = None;
                self.reload();
            }
            Message::SearchChanged(query) => {
                self.search = query;
                self.reload();
            }
            Message::FocusSearch => return iced::widget::operation::focus(SEARCH_ID),
            Message::LibraryViewSelected(view) => {
                self.settings.view = view;
                self.save_settings();
            }
            Message::ToggleMenu(menu) => {
                self.menu = (self.menu != Some(menu)).then_some(menu);
            }
            Message::SortSelected(sort) => {
                self.settings.sort = sort;
                self.menu = None;
                self.save_settings();
                self.reload();
            }
            Message::Dismiss => {
                if self.menu.take().is_none() {
                    self.sheet = None;
                }
            }

            Message::AddFiles => {
                self.menu = None;
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .set_title("Add to Library")
                        .add_filter("Books, PDFs, Audiobooks and Comics", &EXTENSIONS)
                        .pick_files(),
                    |files| {
                        Message::PathsChosen(
                            files
                                .unwrap_or_default()
                                .iter()
                                .map(|f| f.path().to_path_buf())
                                .collect(),
                        )
                    },
                );
            }
            Message::AddFolder => {
                self.menu = None;
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .set_title("Add Folder to Library")
                        .pick_folder(),
                    |folder| {
                        Message::PathsChosen(
                            folder.map(|f| f.path().to_path_buf()).into_iter().collect(),
                        )
                    },
                );
            }
            Message::PathsChosen(paths) => {
                if !paths.is_empty() {
                    return self.start_import(paths, false);
                }
            }
            Message::WatchedFiles(paths) => {
                if !paths.is_empty() {
                    return self.start_import(paths, true);
                }
            }
            Message::ImportFinished(report, quiet) => {
                self.importing = self.importing.saturating_sub(1);
                let report = self.insert_imported(&report);
                self.reload();
                let worth_telling = !report.books.is_empty()
                    || !report.failures.is_empty()
                    || (!quiet && !report.duplicates.is_empty());
                if worth_telling {
                    return self.show_toast(report.summary());
                }
            }
            Message::ToastExpired(id) => {
                if self.toast.as_ref().is_some_and(|(t, _)| *t == id) {
                    self.toast = None;
                }
            }

            Message::ShowInfo(id) => {
                if let Ok(library) = &self.library
                    && let Ok(Some(book)) = library.book(id)
                {
                    self.sheet = Some(Sheet::Info {
                        collections: library.collections_of(id).unwrap_or_default(),
                        book: Box::new(book),
                        confirm_remove: false,
                        notes: library.annotations(id).map_or(0, |a| a.len()),
                    });
                }
            }
            Message::SetWantToRead(value) => {
                if let Some(id) = self.info_book_id() {
                    self.mutate(|l| l.set_want_to_read(id, value));
                    self.refresh_info_sheet();
                }
            }
            Message::SetFinished(value) => {
                if let Some(id) = self.info_book_id() {
                    self.mutate(|l| l.set_finished(id, value));
                    self.refresh_info_sheet();
                }
            }
            Message::SetInCollection(collection, value) => {
                if let Some(id) = self.info_book_id() {
                    self.mutate(|l| {
                        if value {
                            l.add_to_collection(collection, id)
                        } else {
                            l.remove_from_collection(collection, id)
                        }
                    });
                    self.refresh_info_sheet();
                }
            }
            Message::RequestRemove(confirm) => {
                if let Some(Sheet::Info { confirm_remove, .. }) = &mut self.sheet {
                    *confirm_remove = confirm;
                }
            }
            Message::ConfirmRemove => {
                if let Some(id) = self.info_book_id() {
                    let mut close = Task::none();
                    if self.listening.as_ref().is_some_and(|l| l.book.id == id) {
                        close = self.close_player();
                    }
                    let paths = self.paths.clone();
                    self.mutate(|l| {
                        if let Some(book) = l.remove(id)? {
                            import::delete_owned_files(&book, &paths);
                        }
                        Ok(())
                    });
                    self.sheet = None;
                    return close;
                }
            }

            Message::NewCollection => {
                self.sheet = Some(Sheet::Collection {
                    id: None,
                    name: String::new(),
                });
                return iced::widget::operation::focus(COLLECTION_NAME_ID);
            }
            Message::EditCollection(id) => {
                if let Some(c) = self.collections.iter().find(|c| c.id == id) {
                    self.sheet = Some(Sheet::Collection {
                        id: Some(id),
                        name: c.name.clone(),
                    });
                    return iced::widget::operation::focus(COLLECTION_NAME_ID);
                }
            }
            Message::CollectionNameChanged(value) => {
                if let Some(Sheet::Collection { name, .. }) = &mut self.sheet {
                    *name = value;
                }
            }
            Message::SaveCollection => {
                if let Some(Sheet::Collection { id, name }) = self.sheet.clone()
                    && !name.trim().is_empty()
                {
                    let mut created = None;
                    self.mutate(|l| {
                        if let Some(id) = id {
                            l.rename_collection(id, &name)
                        } else {
                            created = Some(l.create_collection(&name)?.id);
                            Ok(())
                        }
                    });
                    self.sheet = None;
                    if let Some(id) = created {
                        self.section = Section::Collection(id);
                        self.reload();
                    }
                }
            }
            Message::DeleteCollection(id) => {
                self.mutate(|l| l.delete_collection(id));
                self.sheet = None;
            }

            Message::Speech(speech::Event::Ended(ticket)) => {
                if ticket == self.speech_ticket
                    && let Some(id) = self.aloud
                {
                    return self.reader_update(id, reader::Message::Aloud(AloudMessage::Ended));
                }
            }
            Message::Speech(speech::Event::Failed(why)) => {
                if let Some(id) = self.aloud {
                    let failed = AloudMessage::Failed(why);
                    return self.reader_update(id, reader::Message::Aloud(failed));
                }
            }
            Message::ReadingTick => {
                let seconds = self.clock.take(Instant::now());
                self.record_reading(seconds);
                self.record_aloud(false);
                self.reload_stats();
            }
            Message::ExportNotes(id, format) => return self.export_notes(id, format),
            Message::NotesExported(result) => match result {
                Some(Ok(1)) => return self.show_toast("Exported 1 note.".into()),
                Some(Ok(n)) => return self.show_toast(format!("Exported {n} notes.")),
                Some(Err(error)) => {
                    return Task::future(
                        rfd::AsyncMessageDialog::new()
                            .set_level(rfd::MessageLevel::Error)
                            .set_title("Your notes could not be exported")
                            .set_description(error)
                            .show(),
                    )
                    .discard();
                }
                None => {}
            },
            Message::OpenGoals => self.sheet = Some(Sheet::Goals),
            Message::SetShowGoals(show) => {
                self.settings.goals.show = show;
                self.save_settings();
            }
            Message::SetDailyMinutes(minutes) => {
                self.settings.goals.daily_minutes = minutes;
                self.save_settings();
            }
            Message::SetYearlyBooks(books) => {
                self.settings.goals.yearly_books = books;
                self.save_settings();
            }

            Message::OpenSettings => {
                self.menu = None;
                self.sheet = Some(Sheet::Settings);
                self.dictionaries
                    .refresh(&self.settings.look_up, &self.paths);
            }
            Message::SetCopyToLibrary(value) => {
                self.settings.copy_to_library = value;
                self.save_settings();
            }
            Message::SetSkip(seconds) => {
                self.settings.audio.skip = seconds;
                self.save_settings();
            }
            Message::ChooseWatchFolder => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .set_title("Choose Auto-Import Folder")
                        .pick_folder(),
                    |folder| Message::WatchFolderChosen(folder.map(|f| f.path().to_path_buf())),
                );
            }
            Message::WatchFolderChosen(folder) => {
                // `None` means the dialog was cancelled: keep the current folder.
                if folder.is_some() {
                    self.settings.watch_folder = folder;
                    self.save_settings();
                }
            }
            Message::ClearWatchFolder => {
                self.settings.watch_folder = None;
                self.save_settings();
            }
            Message::AddDictionary => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .set_title("Add Dictionary")
                        .add_filter("StarDict Dictionary", &["ifo", "zip", "gz", "tgz", "tar"])
                        .pick_file(),
                    |file| Message::DictionaryChosen(file.map(|f| f.path().to_path_buf())),
                );
            }
            Message::DictionaryChosen(Some(source)) => {
                let paths = self.paths.clone();
                return Task::perform(
                    blocking(move || folio_core::dictionaries::install(&source, &paths)),
                    Message::DictionaryAdded,
                );
            }
            Message::DictionaryChosen(None) | Message::Speech(speech::Event::Ready) => {}
            Message::DictionaryAdded(Ok(folders)) => {
                let added = folders.len();
                self.settings.look_up.dictionaries.extend(folders);
                self.save_settings();
                self.dictionaries
                    .refresh(&self.settings.look_up, &self.paths);
                let names: Vec<&str> = self.dictionaries.rows
                    [self.dictionaries.rows.len() - added..]
                    .iter()
                    .map(|r| r.name.as_str())
                    .collect();
                return self.show_toast(format!("Added {}", names.join(", ")));
            }
            Message::DictionaryAdded(Err(error)) => return self.show_toast(error),
            Message::MoveDictionary(index, up) => {
                let list = &mut self.settings.look_up.dictionaries;
                let other = if up {
                    index.checked_sub(1)
                } else {
                    Some(index + 1)
                };
                if let Some(other) = other.filter(|o| *o < list.len())
                    && index < list.len()
                {
                    list.swap(index, other);
                    self.save_settings();
                    self.dictionaries
                        .refresh(&self.settings.look_up, &self.paths);
                }
            }
            Message::RemoveDictionary(index) => {
                if index < self.settings.look_up.dictionaries.len() {
                    let folder = self.settings.look_up.dictionaries.remove(index);
                    folio_core::dictionaries::remove(&folder, &self.paths);
                    self.save_settings();
                    self.dictionaries
                        .refresh(&self.settings.look_up, &self.paths);
                }
            }
        }
        Task::none()
    }

    /// Subscriptions: appearance, window events, keyboard shortcuts and the watch folder.
    pub fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            system::theme_changes().map(Message::AppearanceChanged),
            window::events().filter_map(|(id, event)| match event {
                window::Event::Focused => Some(Message::WindowFocusChanged(id, true)),
                window::Event::Unfocused => Some(Message::WindowFocusChanged(id, false)),
                window::Event::Resized(size) => Some(Message::WindowResized(id, size)),
                window::Event::Closed => Some(Message::WindowClosed(id)),
                window::Event::Rescaled(ratio) => Some(Message::PixelRatio(id, ratio)),
                window::Event::FileHovered(_) => Some(Message::FileHovered),
                window::Event::FilesHoveredLeft => Some(Message::FileHoverLeft),
                window::Event::FileDropped(path) => Some(Message::FileDropped(path)),
                _ => None,
            }),
            keyboard::listen().map(Message::Key),
            speech::events().map(Message::Speech),
            iced::event::listen_with(|event, status, _| {
                let escape = matches!(
                    event,
                    iced::Event::Keyboard(keyboard::Event::KeyPressed {
                        key: keyboard::Key::Named(keyboard::key::Named::Escape),
                        ..
                    })
                );
                (escape && status == iced::event::Status::Captured)
                    .then_some(Message::EscapeInField)
            }),
        ];
        if self.aloud.is_some()
            || self
                .focused
                .is_some_and(|id| self.readers.contains_key(&id))
        {
            subscriptions.push(iced::time::every(clock::TICK).map(|_| Message::ReadingTick));
        }
        if let Some(listening) = &self.listening {
            subscriptions.push(
                player::media::commands().map(|c| Message::Player(player::Message::Command(c))),
            );
            if listening.is_playing() {
                subscriptions.push(
                    iced::time::every(player::TICK).map(|_| Message::Player(player::Message::Tick)),
                );
            }
        }
        if let Some(folder) = &self.settings.watch_folder {
            subscriptions.push(watch::files(folder.clone()).map(Message::WatchedFiles));
        }
        Subscription::batch(subscriptions)
    }

    /// Runs a window task on the library window.
    fn main(&self, task: impl FnOnce(window::Id) -> Task<Message>) -> Task<Message> {
        self.main_window.map_or_else(Task::none, task)
    }

    /// Opens a book in a reader window, or focuses the window already showing it.
    fn open_book(&mut self, id: BookId) -> Task<Message> {
        if let Some((&window, _)) = self.readers.iter().find(|(_, r)| r.book.id == id) {
            return window::gain_focus(window);
        }
        let Ok(library) = &self.library else {
            return Task::none();
        };
        let Ok(Some(book)) = library.book(id) else {
            return Task::none();
        };
        if book.kind == Kind::Audiobook {
            return self.open_audiobook(book);
        }
        if let Err(e) = library.mark_opened(id) {
            tracing::warn!(error = %e, "could not record opening");
        }
        let annotations = library.annotations(id).unwrap_or_else(|e| {
            tracing::error!(error = %e, "could not read annotations");
            Vec::new()
        });
        let mut reader = Reader::new(book).with_annotations(annotations);
        let load = reader.load();
        let (window, open) = window::open(reader::window_settings());
        self.readers.insert(window, reader);
        self.reload();
        Task::batch([
            // PDF pages are drawn for the screen's own pixels.
            open.then(window::scale_factor)
                .map(move |ratio| Message::PixelRatio(window, ratio)),
            load.map(move |m| Message::Reader(window, m)),
        ])
    }

    /// Loads an audiobook in the player and plays it. The one before is put away.
    fn open_audiobook(&mut self, book: Book) -> Task<Message> {
        if self
            .listening
            .as_ref()
            .is_some_and(|l| l.book.id == book.id)
        {
            return self.show_player();
        }
        self.stop_listening();
        let Ok(library) = &self.library else {
            return Task::none();
        };
        let id = book.id;
        if let Err(e) = library.mark_opened(id) {
            tracing::warn!(error = %e, "could not record opening");
        }
        let known = library.audio(id).unwrap_or_else(|e| {
            tracing::error!(error = %e, "could not read chapters");
            None
        });
        let bookmarks = library.annotations(id).unwrap_or_default();
        let speed = library.speed(id).unwrap_or(1.0);
        self.listening = Some(Listening::new(book.clone(), bookmarks, speed));
        self.reload();
        let load = blocking(move || player::load(&book, known).map(Arc::new));
        Task::batch([
            self.show_player(),
            Task::perform(load, move |loaded| {
                Message::Player(player::Message::Loaded(id, loaded))
            }),
        ])
    }

    /// Focuses the player window, opening it if it is closed.
    fn show_player(&mut self) -> Task<Message> {
        if let Some(window) = self.player_window {
            return window::gain_focus(window);
        }
        let (window, open) = window::open(player::window_settings());
        self.player_window = Some(window);
        open.discard()
    }

    /// Stores how far the audiobook was heard.
    fn save_listening(&mut self) {
        let Some(listening) = &mut self.listening else {
            return;
        };
        let seconds = listening.take_heard();
        let id = listening.book.id;
        if let Ok(library) = &self.library
            && let Some((location, progress)) = listening.place()
            && let Err(e) = library.set_position(id, &location, progress)
        {
            tracing::warn!(error = %e, "could not save listening position");
        }
        self.record_listening(id, seconds);
    }

    fn record_listening(&self, id: BookId, seconds: u32) {
        if seconds > 0
            && let Ok(library) = &self.library
            && let Err(e) = library.add_reading(id, time::OffsetDateTime::now_utc(), seconds)
        {
            tracing::warn!(error = %e, "could not record listening time");
        }
    }

    /// Puts the audiobook away.
    fn stop_listening(&mut self) {
        self.save_listening();
        self.listening = None;
        self.media.disconnect();
    }

    /// Puts the audiobook away and closes its window.
    fn close_player(&mut self) -> Task<Message> {
        self.stop_listening();
        self.reload();
        self.player_window
            .take()
            .map_or_else(Task::none, window::close)
    }

    /// Connects to the system's media controls.
    fn connect_media(&self) -> Task<Message> {
        if !cfg!(windows) {
            return Task::done(Message::MediaWindow(None));
        }
        let window = self.main_window.or(self.player_window);
        window
            .or(self.readers.keys().next().copied())
            .map_or_else(Task::none, |window| {
                window::run(window, |window| match window.window_handle()?.as_raw() {
                    RawWindowHandle::Win32(handle) => Ok(Some(handle.hwnd.get())),
                    _ => Ok(None),
                })
                .map(|handle: Result<_, HandleError>| Message::MediaWindow(handle.ok().flatten()))
            })
    }

    fn show_playing(&mut self) {
        if let Some(playing) = self.listening.as_ref().and_then(Listening::now_playing) {
            self.media.show(playing);
        }
    }

    fn player_update(&mut self, message: player::Message) -> Task<Message> {
        let Some(listening) = &mut self.listening else {
            return Task::none();
        };
        let id = listening.book.id;
        let quiet = matches!(message, player::Message::Tick);
        let mut connect = false;
        if let player::Message::Loaded(book, result) = &message {
            // Another book was opened meanwhile.
            if *book != id {
                return Task::none();
            }
            if let (Ok(library), Ok(loaded)) = (&self.library, result) {
                connect = true;
                if loaded.fresh
                    && let Err(e) = library.set_audio(id, &loaded.audio)
                {
                    tracing::warn!(error = %e, "could not store chapters");
                }
            }
        }
        let outcome = listening.update(message, &mut self.settings.audio, Instant::now());
        if let Ok(library) = &self.library {
            for edit in outcome.edits {
                let stored = match &edit {
                    Edit::Save(bookmark) => library.save_annotation(id, bookmark),
                    Edit::Delete(id) => library.delete_annotation(*id),
                };
                if let Err(e) = stored {
                    tracing::error!(error = %e, "could not store a bookmark");
                }
            }
            if let Some(speed) = outcome.speed
                && let Err(e) = library.set_speed(id, speed)
            {
                tracing::warn!(error = %e, "could not store the speed");
            }
            if outcome.finished
                && let Err(e) = library.set_finished(id, true)
            {
                tracing::error!(error = %e, "could not mark the book finished");
            }
        }
        self.record_listening(id, outcome.listened);
        if outcome.save {
            self.save_listening();
        }
        if outcome.settled || outcome.finished {
            self.reload();
        } else if outcome.listened > 0 {
            self.reload_stats();
        }
        if outcome.settings_changed {
            self.save_settings();
        }
        // The system counts on by itself; now and then it is put right.
        if !quiet || outcome.save || outcome.settled {
            self.show_playing();
        }
        let mut tasks = vec![
            outcome
                .task
                .map_or_else(Task::none, |task| task.map(Message::Player)),
        ];
        if connect {
            tasks.push(self.connect_media());
        }
        if let Some(message) = outcome.app {
            tasks.push(self.player_window_update(id, message));
        }
        if self.listening.as_ref().is_some_and(Listening::is_playing) {
            self.pause_aloud();
        }
        Task::batch(tasks)
    }

    /// Speaks a sentence for a reader, instead of anything heard now.
    fn say(&mut self, id: window::Id, text: String) -> Task<Message> {
        let mut task = Task::none();
        let now = Instant::now();
        if self.aloud != Some(id) {
            self.pause_aloud();
            if self.listening.as_ref().is_some_and(Listening::is_playing) {
                task = self.player_update(player::Message::Toggle);
            }
            // From here on, time counts as listened to.
            let seconds = self.clock.take(now);
            self.record_reading(seconds);
            self.aloud = Some(id);
            self.aloud_clock.start(now);
        }
        self.aloud_clock.activity(now);
        self.speech_ticket += 1;
        let settings = &self.settings.reader.speech;
        let voice = self.readers.get(&id).and_then(|r| r.voice(settings));
        speech::speak(speech::Utterance {
            ticket: self.speech_ticket,
            text,
            voice: voice.map(|v| v.id.clone()),
            speed: settings.speed,
            volume: settings.volume,
        });
        task
    }

    /// Stops speaking.
    fn silence(&mut self) {
        speech::stop();
        self.record_aloud(true);
        self.aloud = None;
        // What was heard was not also read.
        self.clock.take(Instant::now());
    }

    /// Pauses the reader that reads aloud, if any.
    fn pause_aloud(&mut self) {
        if let Some(reader) = self.aloud.and_then(|id| self.readers.get_mut(&id)) {
            reader.pause_aloud();
            self.silence();
        }
    }

    /// Stores time spent reading aloud.
    fn record_aloud(&mut self, ends: bool) {
        let Some(book) = self
            .aloud
            .and_then(|id| self.readers.get(&id))
            .map(|r| r.book.id)
        else {
            return;
        };
        let now = Instant::now();
        let seconds = if ends {
            self.aloud_clock.stop(now)
        } else {
            self.aloud_clock.take(now)
        };
        self.record_listening(book, seconds);
    }

    /// Messages of the player about windows and files.
    fn player_window_update(&mut self, book: BookId, message: player::Message) -> Task<Message> {
        match message {
            player::Message::Show => return self.show_player(),
            player::Message::Close => return self.close_player(),
            player::Message::ShowLibrary => return self.show_library(),
            player::Message::ExportNotes(format) => return self.export_notes(book, format),
            _ => {}
        }
        let Some(id) = self.player_window else {
            return Task::none();
        };
        match message {
            player::Message::Drag => window::drag(id),
            player::Message::ToggleMaximize | player::Message::TrafficLight(TrafficLight::Zoom) => {
                window::toggle_maximize(id)
            }
            player::Message::CloseWindow | player::Message::TrafficLight(TrafficLight::Close) => {
                window::close(id)
            }
            player::Message::TrafficLight(TrafficLight::Minimize) => window::minimize(id, true),
            player::Message::ResizeWindow(direction) => window::drag_resize(id, direction),
            _ => Task::none(),
        }
    }

    /// Asks for a file and writes a book's annotations to it, in reading order.
    fn export_notes(&self, id: BookId, format: Format) -> Task<Message> {
        let Ok(library) = &self.library else {
            return Task::none();
        };
        let (Ok(Some(book)), Ok(annotations)) = (library.book(id), library.annotations(id)) else {
            return Task::none();
        };
        let (kind, extension) = match format {
            Format::Markdown => ("Markdown", "md"),
            Format::Json => ("JSON", "json"),
        };
        let name: String = book
            .title
            .chars()
            .map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c })
            .collect();
        let audio = library.audio(id).unwrap_or_default().unwrap_or_default();
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Export Notes")
            .set_file_name(format!("{name} – Notes.{extension}"))
            .add_filter(kind, &[extension])
            .save_file();
        Task::perform(
            async move {
                let file = dialog.await?.path().to_path_buf();
                let write = move || {
                    let save = |entries: &[(String, &folio_core::Annotation)]| {
                        std::fs::write(&file, export::export(&book, entries, format))
                            .map(|()| entries.len())
                            .map_err(|e| e.to_string())
                    };
                    if book.kind == Kind::Audiobook {
                        return save(&player::in_order(&audio, &annotations));
                    }
                    let doc = if matches!(book.kind, Kind::Pdf | Kind::Comic) {
                        // Only page numbers are needed, also of a locked document.
                        folio_layout::Book::paged(book.title.clone(), 0, Vec::new())
                    } else {
                        folio_layout::Book::open(&book.path).map_err(|e| e.to_string())?
                    };
                    save(&reader::notes::in_reading_order(&doc, &annotations))
                };
                Some(blocking(write).await)
            },
            Message::NotesExported,
        )
    }

    /// Focuses the library window, reopening it if it was closed.
    fn show_library(&mut self) -> Task<Message> {
        if let Some(main) = self.main_window {
            return window::gain_focus(main);
        }
        let (main, open) = window::open(window_settings());
        self.main_window = Some(main);
        open.discard()
    }

    fn save_position(&self, reader: &Reader) {
        if reader.document().is_none() {
            return;
        }
        if let Ok(library) = &self.library
            && let Some(location) = reader.stored_location()
            && let Err(e) = library.set_position(
                reader.book.id,
                &location,
                reader.progress(&self.settings.reader),
            )
        {
            tracing::warn!(error = %e, "could not save reading position");
        }
    }

    fn reader_update(&mut self, id: window::Id, message: reader::Message) -> Task<Message> {
        let Some(reader) = self.readers.get_mut(&id) else {
            return Task::none();
        };
        // Background work is not a sign of anybody reading.
        if !matches!(
            message,
            reader::Message::Loaded(_)
                | reader::Message::Laid(..)
                | reader::Message::RestoreScroll
                | reader::Message::SearchFound(..)
                | reader::Message::LookedUp(..)
                | reader::Message::Aloud(AloudMessage::Ended | AloudMessage::Failed(_))
                | reader::Message::Pdf(
                    reader::pdf::PdfMessage::Worker(..) | reader::pdf::PdfMessage::PixelRatio(_)
                )
        ) && self.focused == Some(id)
        {
            self.clock.activity(Instant::now());
        }
        // The voices are listed in the panel.
        if matches!(
            message,
            reader::Message::TogglePanel(reader::Panel::Appearance)
        ) {
            speech::prepare();
        }
        let book = reader.book.id;
        let outcome = reader.update(message, &mut self.settings.reader);
        if let Ok(library) = &self.library {
            store_annotations(library, book, &outcome.edits);
            if outcome.finished {
                if let Err(e) = library.set_finished(book, true) {
                    tracing::error!(error = %e, "could not mark the book finished");
                }
                self.reload();
            }
        }
        let mut tasks = Vec::new();
        if let Some(task) = outcome.task {
            tasks.push(task.map(move |m| Message::Reader(id, m)));
        }
        match outcome.speech {
            Some(Speech::Say(text)) => tasks.push(self.say(id, text)),
            Some(Speech::Silence) if self.aloud == Some(id) => self.silence(),
            _ => {}
        }
        if let Some(asked) = outcome.look_up {
            let found =
                self.dictionaries
                    .look_up(&self.settings.look_up, &self.paths, asked.clone());
            tasks.push(Task::perform(found, move |found| {
                Message::Reader(id, reader::Message::LookedUp(asked, Arc::new(found)))
            }));
        }
        if outcome.moved
            && let Some(reader) = self.readers.get(&id)
        {
            self.save_position(reader);
        }
        if outcome.settings_changed {
            self.save_settings();
            let settings = self.settings.reader.clone();
            for (&other, reader) in &mut self.readers {
                if other != id
                    && let Some(task) = reader.settings_changed(&settings).task
                {
                    tasks.push(task.map(move |m| Message::Reader(other, m)));
                }
            }
        }
        if let Some(action) = outcome.window {
            tasks.push(match action {
                reader::Message::Drag => window::drag(id),
                reader::Message::ToggleMaximize
                | reader::Message::TrafficLight(TrafficLight::Zoom) => window::toggle_maximize(id),
                reader::Message::TrafficLight(TrafficLight::Close) | reader::Message::Close => {
                    window::close(id)
                }
                reader::Message::TrafficLight(TrafficLight::Minimize) => window::minimize(id, true),
                reader::Message::ResizeWindow(direction) => window::drag_resize(id, direction),
                reader::Message::ShowLibrary => self.show_library(),
                reader::Message::ExportNotes(format) => self.export_notes(book, format),
                reader::Message::ToggleFullscreen => window::mode(id).then(move |mode| {
                    window::set_mode(
                        id,
                        if mode == window::Mode::Fullscreen {
                            window::Mode::Windowed
                        } else {
                            window::Mode::Fullscreen
                        },
                    )
                }),
                _ => Task::none(),
            });
        }
        Task::batch(tasks)
    }

    /// The reason the library could not be opened, if it could not.
    pub fn library_error(&self) -> Option<&str> {
        self.library.as_ref().err().map(String::as_str)
    }
}

fn store_annotations(library: &Library, book: BookId, edits: &[Edit]) {
    for edit in edits {
        let stored = match edit {
            Edit::Save(annotation) => library.save_annotation(book, annotation),
            Edit::Delete(id) => library.delete_annotation(*id),
        };
        if let Err(e) = stored {
            tracing::error!(error = %e, "could not store an annotation");
        }
    }
}

/// Maps keyboard shortcuts (⌘ on macOS, Ctrl elsewhere) to messages.
fn shortcut(event: keyboard::Event) -> Option<Message> {
    let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };

    if key == keyboard::Key::Named(keyboard::key::Named::Escape) {
        return Some(Message::Dismiss);
    }
    if !modifiers.command() {
        return None;
    }

    match key.as_ref() {
        keyboard::Key::Character("f") => Some(Message::FocusSearch),
        keyboard::Key::Character(",") => Some(Message::OpenSettings),
        keyboard::Key::Character("a" | "A") if modifiers.shift() => Some(Message::AddFiles),
        keyboard::Key::Character("0") => Some(Message::SectionSelected(Section::Home)),
        keyboard::Key::Character(digit) => digit
            .parse::<usize>()
            .ok()
            .and_then(|n| Section::LIBRARY.get(n.checked_sub(1)?))
            .map(|&s| Message::SectionSelected(s)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::{Event, Key, Location, Modifiers, key};

    fn press(c: &str, modifiers: Modifiers) -> Event {
        Event::KeyPressed {
            key: Key::Character(c.into()),
            modified_key: Key::Character(c.into()),
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }
    }

    fn command() -> Modifiers {
        if cfg!(target_os = "macos") {
            Modifiers::LOGO
        } else {
            Modifiers::CTRL
        }
    }

    fn app() -> (tempfile::TempDir, Folio) {
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = Folio::with_paths(AppPaths::rooted(dir.path()));
        (dir, app)
    }

    #[test]
    fn command_digit_selects_library_section() {
        assert!(matches!(
            shortcut(press("1", command())),
            Some(Message::SectionSelected(Section::All))
        ));
        assert!(matches!(
            shortcut(press("0", command())),
            Some(Message::SectionSelected(Section::Home))
        ));
        assert!(matches!(
            shortcut(press("7", command())),
            Some(Message::SectionSelected(Section::Comics))
        ));
        assert!(matches!(
            shortcut(press("8", command())),
            Some(Message::SectionSelected(Section::Unread))
        ));
        assert!(shortcut(press("9", command())).is_none());
        assert!(matches!(
            shortcut(press("A", command() | Modifiers::SHIFT)),
            Some(Message::AddFiles)
        ));
    }

    #[test]
    fn plain_keys_are_not_shortcuts() {
        assert!(shortcut(press("f", Modifiers::empty())).is_none());
    }

    #[test]
    fn selecting_a_section_updates_title() {
        let (_dir, mut app) = app();
        let _ = app.update(Message::SectionSelected(Section::Pdfs));
        assert_eq!(app.title(app.main_window.unwrap()), "Folio — PDFs");
    }

    #[test]
    fn collections_can_be_created_renamed_and_deleted() {
        let (_dir, mut app) = app();
        let _ = app.update(Message::NewCollection);
        let _ = app.update(Message::CollectionNameChanged("Sci-Fi".into()));
        let _ = app.update(Message::SaveCollection);
        assert_eq!(app.collections.len(), 1);
        let id = app.collections[0].id;
        assert_eq!(app.section, Section::Collection(id));
        assert_eq!(app.section_title(), "Sci-Fi");

        let _ = app.update(Message::EditCollection(id));
        let _ = app.update(Message::CollectionNameChanged("Space".into()));
        let _ = app.update(Message::SaveCollection);
        assert_eq!(app.section_title(), "Space");

        let _ = app.update(Message::DeleteCollection(id));
        assert_eq!(app.collections, [] as [folio_core::Collection; 0]);
        assert_eq!(app.section, Section::All);
    }

    #[test]
    fn blank_collection_names_are_ignored() {
        let (_dir, mut app) = app();
        let _ = app.update(Message::NewCollection);
        let _ = app.update(Message::CollectionNameChanged("   ".into()));
        let _ = app.update(Message::SaveCollection);
        assert_eq!(app.collections, [] as [folio_core::Collection; 0]);
        assert!(app.sheet.is_some());
    }

    #[test]
    fn sort_and_view_are_persisted() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::rooted(dir.path());
        let (mut app, _) = Folio::with_paths(paths.clone());
        let _ = app.update(Message::SortSelected(Sort::Author));
        let _ = app.update(Message::LibraryViewSelected(LibraryView::List));

        let (reopened, _) = Folio::with_paths(paths);
        assert_eq!(reopened.settings.sort, Sort::Author);
        assert_eq!(reopened.settings.view, LibraryView::List);
    }

    #[test]
    fn goals_are_persisted() {
        let (_dir, mut app) = app();
        let _ = app.update(Message::SetDailyMinutes(45));
        let _ = app.update(Message::SetYearlyBooks(30));
        let _ = app.update(Message::SetShowGoals(false));
        let saved = Settings::load(&app.paths.settings_file()).unwrap().goals;
        assert_eq!(
            (saved.daily_minutes, saved.yearly_books, saved.show),
            (45, 30, false)
        );
    }

    #[test]
    fn escape_closes_menu_before_sheet() {
        let (_dir, mut app) = app();
        let _ = app.update(Message::OpenSettings);
        let _ = app.update(Message::ToggleMenu(Menu::Sort));
        let _ = app.update(Message::Dismiss);
        assert!(app.menu.is_none() && app.sheet.is_some());
        let _ = app.update(Message::Dismiss);
        assert!(app.sheet.is_none());
    }

    #[test]
    fn racing_imports_of_the_same_file_add_it_once() {
        let (dir, mut app) = app();
        let file = dir.path().join("scan.pdf");
        std::fs::write(&file, b"%PDF-1.7 test").unwrap();
        let none = HashSet::new();
        let first = import::import(std::slice::from_ref(&file), &none, &app.paths, true);
        let second = import::import(std::slice::from_ref(&file), &none, &app.paths, true);
        let loser_copy = second.books[0].path.clone();

        let _ = app.update(Message::ImportFinished(Arc::new(first), true));
        let _ = app.update(Message::ImportFinished(Arc::new(second), true));

        assert_eq!(app.books.len(), 1);
        assert!(
            !loser_copy.exists(),
            "the duplicate copy must be cleaned up"
        );
        assert!(app.toast.as_ref().is_some_and(|(_, t)| t == "Added 1 item"));
    }

    #[test]
    fn cancelled_folder_dialog_keeps_watch_folder() {
        let (_dir, mut app) = app();
        let _ = app.update(Message::WatchFolderChosen(Some("/books".into())));
        let _ = app.update(Message::WatchFolderChosen(None));
        assert_eq!(app.settings.watch_folder, Some("/books".into()));
        let _ = app.update(Message::ClearWatchFolder);
        assert_eq!(app.settings.watch_folder, None);
    }
}
