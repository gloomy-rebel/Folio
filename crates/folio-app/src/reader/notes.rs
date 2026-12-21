//! Highlights, notes, bookmarks and search of a reader window.

use std::sync::Arc;

use folio_aqua::controls::{accent_button, borderless_button_style, push_button, text_field};
use folio_aqua::icon::{Icon, icon};
use folio_aqua::overlay::{floating, menu_item, modal};
use folio_aqua::theme::{tokens, ui_font, ui_font_weight};
use folio_aqua::tokens::text_size;
use folio_core::export::Format;
use folio_core::{Annotation, AnnotationId, MarkColor, MarkKind, ReaderSettings, ReadingMode};
use folio_layout::search::Match;
use folio_layout::widget::{Flag, Mark, MarkStyle, PageView};
use folio_layout::{Book, Locator};
use iced::widget::{
    Column, Row, button, column, container, row, scrollable, space, text, text_editor,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, Size, Task, Theme, font,
};

use super::{Edit, FOOTER, Message, Outcome, Palette, Panel, Reader, SELECTION, TOOLBAR, look_up};

/// Most search results listed.
const SEARCH_LIMIT: usize = 500;
/// The search field.
const SEARCH_ID: &str = "reader-search";
/// Characters of text that name a bookmark.
const BOOKMARK_CHARS: usize = 80;
/// Bookmark ribbons.
pub(super) const RIBBON: Color = Color::from_rgb(0.91, 0.26, 0.24);
/// Width of the side panels' content.
const PANEL_WIDTH: f32 = 320.0;

/// What the side panel lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// Thumbnails of a PDF's pages.
    Pages,
    #[default]
    Contents,
    Bookmarks,
    Notes,
}

/// An annotation and where its text is in the book as laid out now; `None` when the
/// text is no longer in the book.
#[derive(Debug, Clone)]
struct Placed {
    annotation: Annotation,
    range: Option<(Locator, Locator)>,
}

impl Placed {
    fn is_bookmark(&self) -> bool {
        self.annotation.kind == MarkKind::Bookmark
    }
}

/// The small bar with colours and actions next to selected or marked text.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bar {
    /// The pointer when it opened.
    pub(super) at: Point,
    /// The marked text it is about, or the selection.
    target: Option<AnnotationId>,
    /// Opened with the right button: show the whole menu.
    menu: bool,
}

#[derive(Debug)]
struct Editor {
    id: AnnotationId,
    content: text_editor::Content,
}

#[derive(Debug, Default)]
struct Search {
    query: String,
    found: Arc<Vec<Match>>,
    current: Option<usize>,
    ticket: u64,
}

/// Annotations, search and their panels.
#[derive(Debug, Default)]
pub(super) struct Notes {
    /// In reading order once the book is open; annotations without a place last.
    placed: Vec<Placed>,
    pub(super) bar: Option<Bar>,
    editor: Option<Editor>,
    tab: Tab,
    search: Search,
    /// The colour used last, for notes on fresh selections.
    color: MarkColor,
    /// What the last removal took away, for undo.
    removed: Vec<Annotation>,
}

impl Notes {
    /// Lists the pages first, for comics: they have no contents.
    pub(super) fn show_pages(&mut self) {
        self.tab = Tab::Pages;
    }

    pub(super) fn new(annotations: Vec<Annotation>) -> Self {
        Self {
            placed: annotations
                .into_iter()
                .map(|annotation| Placed {
                    annotation,
                    range: None,
                })
                .collect(),
            ..Self::default()
        }
    }

    /// Finds every annotation's text in the book that was just opened, and returns
    /// those whose stored position had to be corrected.
    pub(super) fn place(&mut self, doc: &Book) -> Vec<Annotation> {
        let mut corrected = Vec::new();
        for placed in &mut self.placed {
            let a = &mut placed.annotation;
            let (Ok(start), Ok(end)) = (a.start.parse(), a.end.parse()) else {
                continue;
            };
            placed.range = doc.find_anchor(start, end, &a.anchor);
            if let Some((found, until)) = placed.range
                && (found, until) != (start, end)
            {
                a.start = found.to_string();
                a.end = until.to_string();
                corrected.push(a.clone());
            }
        }
        self.sort();
        corrected
    }

    /// Places the annotations on a page whose text has just become known.
    pub(super) fn place_page(&mut self, doc: &Book, page: usize) {
        let mut found = false;
        for placed in self.placed.iter_mut().filter(|p| p.range.is_none()) {
            let a = &placed.annotation;
            if let (Ok(start), Ok(end)) = (a.start.parse::<Locator>(), a.end.parse::<Locator>())
                && end.chapter == page
                && doc.anchor_text(start, end) == a.anchor
            {
                placed.range = Some((start, end));
                found = true;
            }
        }
        if found {
            self.sort();
        }
    }

    pub(super) fn shows_pages(&self) -> bool {
        self.tab == Tab::Pages
    }

    fn sort(&mut self) {
        self.placed
            .sort_by_key(|p| (p.range.is_none(), p.range, p.annotation.created_at));
    }

    fn get(&self, id: AnnotationId) -> Option<&Placed> {
        self.placed.iter().find(|p| p.annotation.id == id)
    }

    /// The marked text at `at`.
    fn mark_at(&self, at: Locator) -> Option<AnnotationId> {
        self.placed
            .iter()
            .filter(|p| !p.is_bookmark())
            .find(|p| p.range.is_some_and(|(s, e)| s <= at && at <= e))
            .map(|p| p.annotation.id)
    }

    fn is_editing(&self) -> bool {
        self.editor.is_some()
    }
}

/// The colour as shown in menus and lists.
fn solid(color: MarkColor) -> Color {
    match color {
        MarkColor::Yellow => Color::from_rgb8(250, 205, 60),
        MarkColor::Green => Color::from_rgb8(116, 203, 106),
        MarkColor::Blue => Color::from_rgb8(96, 169, 242),
        MarkColor::Pink => Color::from_rgb8(245, 118, 156),
        MarkColor::Purple => Color::from_rgb8(172, 132, 232),
    }
}

/// The colour behind text: strong enough to see, weak enough to read through.
fn behind_text(color: MarkColor, colors: Palette) -> Color {
    Color {
        a: if colors.dark { 0.34 } else { 0.45 },
        ..solid(color)
    }
}

fn small<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(content)
        .size(text_size::CALLOUT)
        .font(ui_font())
        .style(|theme: &Theme| text::Style {
            color: Some(tokens(theme).secondary_label),
        })
}

fn plain<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(content).size(text_size::BODY).font(ui_font())
}

/// `text` on one line, cut to about `chars` characters.
fn excerpt(text: &str, chars: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(chars) {
        Some((i, _)) => format!("{}…", line[..i].trim_end()),
        None => line,
    }
}

impl Reader {
    /// The part of the book on screen, from its first position up to the first one
    /// after it.
    fn visible_range(&self, settings: &ReaderSettings) -> Option<(Locator, Locator)> {
        let end_of_book = Locator {
            chapter: usize::MAX,
            block: 0,
            offset: 0,
        };
        if let Some(pdf) = &self.pdf {
            let (first, last) = pdf.visible_pages()?;
            let first = if pdf.layout() == folio_core::PdfLayout::Continuous {
                // The page being read, not the rest of the one before it.
                pdf.page().max(first)
            } else {
                first
            };
            let last = last.min(first + 1);
            let last = if pdf.layout() == folio_core::PdfLayout::Double {
                last
            } else {
                first
            };
            return Some((Locator::chapter(first), Locator::chapter(last + 1)));
        }
        if settings.mode == ReadingMode::Scroll {
            let height = (self.size.height - TOOLBAR - FOOTER).max(0.0);
            let start = self.locator_at_offset(self.scroll_offset, settings)?;
            let end = self.locator_at_offset(self.scroll_offset + height, settings)?;
            return Some((start, if end > start { end } else { end_of_book }));
        }
        let pages = self.shown_pages(settings);
        let (layout, index) = pages[0]?;
        let (last, last_index) = pages[1].filter(|_| self.spread(settings)).or(pages[0])?;
        let end = last
            .pages
            .get(last_index + 1)
            .map_or(Locator::chapter(last.chapter + 1), |page| page.start);
        Some((layout.pages.get(index)?.start, end))
    }

    /// Bookmarks on the part of the book on screen.
    fn visible_bookmarks(&self, settings: &ReaderSettings) -> Vec<AnnotationId> {
        let Some((start, end)) = self.visible_range(settings) else {
            return Vec::new();
        };
        self.notes
            .placed
            .iter()
            .filter(|p| p.is_bookmark() && p.range.is_some_and(|(at, _)| start <= at && at < end))
            .map(|p| p.annotation.id)
            .collect()
    }

    /// Whether the page on screen has a bookmark.
    pub(super) fn is_bookmarked(&self, settings: &ReaderSettings) -> bool {
        !self.visible_bookmarks(settings).is_empty()
    }

    fn add(
        &mut self,
        range: (Locator, Locator),
        mut annotation: Annotation,
        outcome: &mut Outcome,
    ) {
        annotation.start = range.0.to_string();
        annotation.end = range.1.to_string();
        outcome.edits.push(Edit::Save(Box::new(annotation.clone())));
        self.notes.placed.push(Placed {
            annotation,
            range: Some(range),
        });
        self.notes.sort();
    }

    fn remove(&mut self, ids: &[AnnotationId], outcome: &mut Outcome) {
        let notes = &mut self.notes;
        let (gone, kept) = std::mem::take(&mut notes.placed)
            .into_iter()
            .partition(|p| ids.contains(&p.annotation.id));
        notes.placed = kept;
        notes.removed = gone.into_iter().map(|p: Placed| p.annotation).collect();
        outcome.edits.extend(ids.iter().map(|id| Edit::Delete(*id)));
    }

    /// Marks the selected text. Marks it overlaps become part of the new one, with
    /// their notes, so text is never marked twice.
    fn mark_selection(
        &mut self,
        kind: MarkKind,
        color: MarkColor,
        outcome: &mut Outcome,
    ) -> Option<AnnotationId> {
        let (mut start, mut end) = self.selection?.range()?;
        let doc = Arc::clone(self.document()?);
        let mut notes = Vec::new();
        let mut overlapped = Vec::new();
        for p in self.notes.placed.iter().filter(|p| !p.is_bookmark()) {
            if let Some((s, e)) = p.range
                && s < end
                && e > start
            {
                overlapped.push((p.annotation.id, s, e));
                if !p.annotation.note.is_empty() {
                    notes.push(p.annotation.note.clone());
                }
            }
        }
        for (_, s, e) in &overlapped {
            start = start.min(*s);
            end = end.max(*e);
        }
        let text = doc.text_between(start, end);
        if text.trim().is_empty() {
            return None;
        }
        for (id, ..) in &overlapped {
            self.notes.placed.retain(|p| p.annotation.id != *id);
            outcome.edits.push(Edit::Delete(*id));
        }
        let id = AnnotationId::new();
        self.add(
            (start, end),
            Annotation {
                id,
                kind,
                color,
                start: String::new(),
                end: String::new(),
                text,
                anchor: doc.anchor_text(start, end),
                note: notes.join("\n\n"),
                created_at: time::OffsetDateTime::now_utc(),
            },
            outcome,
        );
        self.selection = None;
        Some(id)
    }

    fn change(&mut self, id: AnnotationId, outcome: &mut Outcome, f: impl FnOnce(&mut Annotation)) {
        if let Some(p) = self.notes.placed.iter_mut().find(|p| p.annotation.id == id) {
            f(&mut p.annotation);
            outcome
                .edits
                .push(Edit::Save(Box::new(p.annotation.clone())));
        }
    }

    fn edit_note(&mut self, id: AnnotationId) -> Option<Task<Message>> {
        let note = &self.notes.get(id)?.annotation.note;
        self.notes.editor = Some(Editor {
            id,
            content: text_editor::Content::with_text(note),
        });
        self.notes.bar = None;
        self.panel = None;
        Some(iced::widget::operation::focus(NOTE_ID))
    }

    fn toggle_bookmark(&mut self, settings: &ReaderSettings, outcome: &mut Outcome) {
        let here = self.visible_bookmarks(settings);
        if !here.is_empty() {
            self.remove(&here, outcome);
            return;
        }
        let Some(doc) = self.document().cloned() else {
            return;
        };
        let start = if settings.mode == ReadingMode::Scroll {
            self.location
        } else {
            match self.visible_range(settings) {
                Some((start, _)) => start,
                None => return,
            }
        };
        let end = doc.passage_end(start, BOOKMARK_CHARS);
        let annotation = Annotation {
            id: AnnotationId::new(),
            kind: MarkKind::Bookmark,
            color: MarkColor::default(),
            start: String::new(),
            end: String::new(),
            text: doc.text_between(start, end),
            anchor: doc.anchor_text(start, end),
            note: String::new(),
            created_at: time::OffsetDateTime::now_utc(),
        };
        self.add((start, end), annotation, outcome);
    }

    /// Opens the bar for a click on marked text, or for a finished selection.
    pub(super) fn open_bar(&mut self, at: Point, clicked: Option<Locator>) {
        let target = clicked.and_then(|position| self.notes.mark_at(position));
        let selected = self.selection.is_some_and(|s| s.range().is_some());
        self.notes.bar = (target.is_some() || selected).then_some(Bar {
            at,
            target,
            menu: false,
        });
    }

    /// Opens the right-click menu: about the selection, the marked text, or else the
    /// word under the pointer.
    pub(super) fn open_menu(&mut self, at: Point, position: Locator) {
        let mut target = None;
        if !self.selection.is_some_and(|s| s.contains(position)) {
            target = self.notes.mark_at(position);
            self.selection = match (target, self.document()) {
                (None, Some(doc)) => {
                    let (start, end) = doc.word_range(position);
                    Some(crate::selection::Selection::new(start, end))
                }
                _ => None,
            };
        }
        self.notes.bar = Some(Bar {
            at,
            target,
            menu: true,
        });
    }

    /// The text "Copy" copies: the marked text its menu is about, or the selection.
    pub(super) fn text_to_copy(&self) -> Option<String> {
        match self.notes.bar.and_then(|bar| bar.target) {
            Some(id) => Some(self.notes.get(id)?.annotation.text.clone()),
            None => self.selected_text(),
        }
    }

    fn search_for(&mut self, query: String) -> Option<Task<Message>> {
        let search = &mut self.notes.search;
        search.query = query;
        search.ticket += 1;
        search.current = None;
        if search.query.trim().is_empty() {
            search.found = Arc::default();
            return None;
        }
        let (query, ticket) = (search.query.clone(), search.ticket);
        let doc = Arc::clone(self.document()?);
        Some(Task::perform(
            crate::app::blocking(move || Arc::new(doc.search(&query, SEARCH_LIMIT))),
            move |found| Message::SearchFound(ticket, found),
        ))
    }

    /// Searches again, after more of the text has become known.
    pub(super) fn repeat_search(&mut self) -> Option<Task<Message>> {
        let current = self.notes.search.current;
        let task = self.search_for(self.notes.search.query.clone());
        self.notes.search.current = current;
        task
    }

    fn step_search(&mut self, forward: bool, settings: &ReaderSettings) -> Option<Task<Message>> {
        let found = &self.notes.search.found;
        let count = found.len();
        if count == 0 {
            return None;
        }
        let next = match (self.notes.search.current, forward) {
            (Some(i), true) => (i + 1) % count,
            (Some(i), false) => (i + count - 1) % count,
            // Start from the page on screen, wrapping around at the ends.
            (None, true) => found.partition_point(|m| m.start < self.location) % count,
            (None, false) => {
                (found.partition_point(|m| m.start < self.location) + count - 1) % count
            }
        };
        self.show_match(next, settings)
    }

    fn show_match(&mut self, index: usize, settings: &ReaderSettings) -> Option<Task<Message>> {
        let at = self.notes.search.found.get(index)?.start;
        self.notes.search.current = Some(index);
        Some(self.go_to(at, settings))
    }

    /// Handles the messages of this module.
    pub(super) fn update_notes(
        &mut self,
        message: NotesMessage,
        settings: &ReaderSettings,
        outcome: &mut Outcome,
    ) {
        use NotesMessage as M;
        match message {
            M::Mark(kind, color) => {
                self.notes.color = color;
                if let Some(id) = self.notes.bar.and_then(|bar| bar.target) {
                    self.change(id, outcome, |a| (a.kind, a.color) = (kind, color));
                } else {
                    self.mark_selection(kind, color, outcome);
                }
                self.notes.bar = None;
            }
            M::AddNote => {
                let id = match self.notes.bar.and_then(|bar| bar.target) {
                    Some(id) => Some(id),
                    None => self.mark_selection(MarkKind::Highlight, self.notes.color, outcome),
                };
                outcome.task = id.and_then(|id| self.edit_note(id));
            }
            M::Type(action) => {
                if let Some(editor) = &mut self.notes.editor {
                    editor.content.perform(action);
                }
            }
            M::SaveNote => {
                if let Some(editor) = self.notes.editor.take() {
                    let note = editor.content.text().trim().to_owned();
                    self.change(editor.id, outcome, |a| a.note = note);
                }
            }
            M::CancelNote => self.notes.editor = None,
            M::Remove(id) => {
                self.remove(&[id], outcome);
                self.notes.bar = None;
            }
            M::Undo => {
                for annotation in std::mem::take(&mut self.notes.removed) {
                    if let (Ok(start), Ok(end)) = (annotation.start.parse(), annotation.end.parse())
                    {
                        self.add((start, end), annotation, outcome);
                    }
                }
            }
            M::ToggleBookmark => self.toggle_bookmark(settings, outcome),
            M::CloseBar => self.notes.bar = None,
            M::ShowTab(tab) => {
                self.notes.tab = tab;
                if tab == Tab::Pages {
                    outcome.task = self.scroll_thumbnails();
                }
            }
            M::OpenSearch => {
                self.notes.bar = None;
                self.panel = Some(Panel::Search);
                outcome.task = Some(iced::widget::operation::focus(SEARCH_ID));
            }
            M::SearchChanged(query) => outcome.task = self.search_for(query),
            M::Find(forward) => outcome.task = self.step_search(forward, settings),
            M::ShowMatch(index) => {
                self.panel = None;
                outcome.task = self.show_match(index, settings);
            }
            M::ClearSearch => {
                self.search_for(String::new());
            }
        }
    }

    pub(super) fn search_found(&mut self, ticket: u64, found: Arc<Vec<Match>>) {
        if ticket == self.notes.search.ticket {
            self.notes.search.found = found;
        }
    }

    /// Whether typing belongs to a text field: `Some(true)` while a note is edited,
    /// `Some(false)` while the search panel is open.
    pub(super) fn typing(&self) -> Option<bool> {
        if self.notes.is_editing() {
            Some(true)
        } else {
            (self.panel == Some(Panel::Search)).then_some(false)
        }
    }

    /// What Escape does while a text field has the keyboard: one press saves the
    /// note or closes the search panel, rather than only leaving the field.
    pub fn escape_typing(&self) -> Option<Message> {
        Some(if self.typing()? {
            Message::Notes(NotesMessage::SaveNote)
        } else {
            Message::ClosePanel
        })
    }

    pub(super) fn has_search(&self) -> bool {
        !self.notes.search.query.is_empty()
    }

    /// Makes a page selectable and draws marks, matches and the selection on it.
    pub(super) fn interactive<'a>(
        &self,
        view: PageView<'a, Message>,
        chapter: usize,
        colors: Palette,
    ) -> PageView<'a, Message> {
        let (marks, flags) = self.marks_on(chapter, colors);
        view.color(colors.text)
            .on_pointer(Message::Pointer)
            .marks(marks)
            .flags(flags)
    }

    /// Marks, matches and the selection in a chapter, and signs for its margin.
    pub(super) fn marks_on(&self, chapter: usize, colors: Palette) -> (Vec<Mark>, Vec<Flag>) {
        let touches = |(s, e): (Locator, Locator)| s.chapter <= chapter && chapter <= e.chapter;
        let mut marks = Vec::new();
        let mut flags = Vec::new();
        for p in &self.notes.placed {
            let Some((start, end)) = p.range.filter(|r| touches(*r)) else {
                continue;
            };
            let a = &p.annotation;
            if p.is_bookmark() {
                flags.push(Flag {
                    at: start,
                    color: RIBBON,
                    ribbon: true,
                });
                continue;
            }
            let (color, style) = if a.kind == MarkKind::Underline {
                (solid(a.color), MarkStyle::Underline)
            } else {
                (behind_text(a.color, colors), MarkStyle::Highlight)
            };
            marks.push(Mark {
                start,
                end,
                color,
                style,
            });
            if !a.note.is_empty() {
                flags.push(Flag {
                    at: start,
                    color: solid(a.color),
                    ribbon: false,
                });
            }
        }
        let found = &self.notes.search.found;
        let first = found.partition_point(|m| m.start.chapter < chapter);
        for (i, m) in found.iter().enumerate().skip(first) {
            if m.start.chapter > chapter {
                break;
            }
            let current = self.notes.search.current == Some(i);
            marks.push(Mark {
                start: m.start,
                end: m.end,
                color: Color::from_rgba8(255, 149, 0, if current { 0.75 } else { 0.32 }),
                style: MarkStyle::Highlight,
            });
        }
        marks.extend(self.spoken_mark(chapter));
        if let Some((start, end)) = self.selection.and_then(|s| s.range()) {
            marks.push(Mark {
                start,
                end,
                color: SELECTION,
                style: MarkStyle::Selection,
            });
        }
        (marks, flags)
    }

    /// Lays the bar or menu and the note editor over `screen`.
    pub(super) fn note_layers<'a>(&'a self, screen: Element<'a, Message>) -> Element<'a, Message> {
        let (offset, align, content) = match (&self.look_up, self.notes.bar) {
            (Some(look_up), _) => {
                let (above, room) = room_beside(look_up.at, look_up::HEIGHT, self.size.height);
                let (width, content) = self.look_up_view(look_up, room);
                let (offset, align) = beside(look_up.at, width, above, self.size);
                (offset, align, Some(content))
            }
            (None, Some(bar)) => {
                let (width, height, content) = self.bar_view(bar);
                let (above, _) = room_beside(bar.at, height, self.size.height);
                let (offset, align) = beside(bar.at, width, above, self.size);
                (offset, align, Some(content))
            }
            (None, None) => (Padding::ZERO, Alignment::Start, None),
        };
        let screen = floating(screen, content, offset, align);
        let sheet = self.notes.editor.as_ref().map(|editor| {
            let quote = self
                .notes
                .get(editor.id)
                .map(|p| excerpt(&p.annotation.text, 160))
                .unwrap_or_default();
            column![
                small(quote),
                text_editor(&editor.content)
                    .id(NOTE_ID)
                    .placeholder("Write a note…")
                    .on_action(|action| Message::Notes(NotesMessage::Type(action)))
                    .font(ui_font())
                    .size(text_size::BODY + 1.0)
                    .height(150),
                row![
                    space().width(Length::Fill),
                    push_button("Cancel", Some(Message::Notes(NotesMessage::CancelNote))),
                    accent_button("Save", Some(Message::Notes(NotesMessage::SaveNote))),
                ]
                .spacing(8),
            ]
            .spacing(12)
            .width(400)
            .into()
        });
        // Clicking beside the sheet keeps what was written.
        modal(screen, sheet, Message::Notes(NotesMessage::SaveNote))
    }

    /// The bar's content with its width and height.
    #[allow(clippy::too_many_lines)]
    fn bar_view(&self, bar: Bar) -> (f32, f32, Element<'_, Message>) {
        use NotesMessage as M;
        let marked = bar.target.and_then(|id| self.notes.get(id));
        let kind = marked.map(|p| p.annotation.kind);
        let mut colors: Vec<Element<'_, Message>> = MarkColor::ALL
            .into_iter()
            .map(|color| {
                let current = kind == Some(MarkKind::Highlight)
                    && marked.is_some_and(|p| p.annotation.color == color);
                button(space().width(18).height(18))
                    .padding(0)
                    .on_press(Message::Notes(M::Mark(MarkKind::Highlight, color)))
                    .style(move |theme: &Theme, status| button::Style {
                        background: Some(Background::Color(solid(color))),
                        border: Border::default().rounded(9.0).width(2.0).color(
                            if current || status == button::Status::Hovered {
                                tokens(theme).label
                            } else {
                                Color::TRANSPARENT
                            },
                        ),
                        ..button::Style::default()
                    })
                    .into()
            })
            .collect();
        let underline = marked.map_or(self.notes.color, |p| p.annotation.color);
        colors.push(
            button(
                column![
                    plain("U").font(ui_font_weight(font::Weight::Semibold)),
                    container(space().width(12).height(2)).style(move |_| container::Style {
                        background: Some(Background::Color(solid(underline))),
                        ..container::Style::default()
                    }),
                ]
                .align_x(Alignment::Center),
            )
            .padding([1, 6])
            .on_press(Message::Notes(M::Mark(MarkKind::Underline, underline)))
            .style(borderless_button_style)
            .into(),
        );
        let colors = Row::with_children(colors)
            .spacing(7)
            .align_y(Alignment::Center);

        let has_note = marked.is_some_and(|p| !p.annotation.note.is_empty());
        let selected = self.text_to_copy();
        let copy = selected.as_ref().map(|_| Message::Copy);
        let look_up_label = match selected.as_deref().and_then(super::look_up::wanted) {
            Some(text) => format!("Look Up “{}”", excerpt(&text, 18)),
            None => "Look Up".to_owned(),
        };
        if !bar.menu {
            let action = |label, message| {
                button(plain(label))
                    .padding([3, 7])
                    .on_press_maybe(message)
                    .style(borderless_button_style)
            };
            let note = if has_note { "Edit Note" } else { "Note" };
            let look_up = copy.as_ref().map(|_| Message::LookUp);
            let mut actions = row![colors, action(note, Some(Message::Notes(M::AddNote)))]
                .push(action("Look Up", look_up))
                .push(action("Copy", copy))
                .spacing(6)
                .align_y(Alignment::Center);
            let mut width = 370.0;
            if let Some(p) = marked {
                let remove = Message::Notes(M::Remove(p.annotation.id));
                actions = actions.push(action("Remove", Some(remove)));
                width += 100.0;
            }
            let Some(note) = marked.map(|p| &p.annotation.note).filter(|n| !n.is_empty()) else {
                return (width, 44.0, container(actions).padding([1, 6]).into());
            };
            let content = column![
                container(scrollable(plain(note.as_str()).width(Length::Fill))).max_height(120.0),
                actions,
            ]
            .spacing(8)
            .width(width);
            return (width, 180.0, container(content).padding(6).into());
        }
        let mut entries = column![
            container(colors).padding([4, 8]),
            menu_item(
                if has_note {
                    "Edit Note…"
                } else {
                    "Add Note…"
                },
                false,
                Some(Message::Notes(M::AddNote)),
            ),
            menu_item(look_up_label, false, copy.as_ref().map(|_| Message::LookUp)),
            menu_item("Copy", false, copy),
            menu_item("Select Section", false, Some(Message::SelectSection)),
        ]
        .width(220);
        if let Some(p) = marked {
            entries = entries.push(menu_item(
                "Remove",
                false,
                Some(Message::Notes(M::Remove(p.annotation.id))),
            ));
        }
        (230.0, 175.0, entries.into())
    }

    /// The panel with contents, bookmarks and notes.
    pub(super) fn side_panel<'a>(&'a self, doc: &'a Book) -> Element<'a, Message> {
        let tab = self.notes.tab;
        let pages = self.pdf.as_ref().map(|_| ("Pages", Tab::Pages));
        let tabs = pages.into_iter().chain([
            ("Contents", Tab::Contents),
            ("Bookmarks", Tab::Bookmarks),
            ("Notes", Tab::Notes),
        ]);
        // Comics are pictures: nothing to list or to mark.
        let comic = self.is_comic();
        let tabs =
            tabs.filter(move |(_, value)| !comic || matches!(value, Tab::Pages | Tab::Bookmarks));
        let tabs = tabs.map(|(label, value)| {
            button(plain(label).size(text_size::CALLOUT + 1.0).center())
                .width(Length::Fill)
                .padding([4, 0])
                .on_press(Message::Notes(NotesMessage::ShowTab(value)))
                .style(move |theme: &Theme, status| {
                    if tab == value {
                        folio_aqua::controls::accent_button_style(theme, status)
                    } else {
                        folio_aqua::controls::push_button_style(theme, status)
                    }
                })
                .into()
        });
        let content = match tab {
            Tab::Pages => match &self.pdf {
                Some(pdf) => self.thumbnails(pdf),
                None => space().into(),
            },
            Tab::Contents => self.contents_list(doc),
            Tab::Bookmarks => self.annotation_list(doc, true),
            Tab::Notes => self.annotation_list(doc, false),
        };
        column![Row::with_children(tabs).spacing(4), content]
            .spacing(10)
            .width(PANEL_WIDTH)
            .max_width(PANEL_WIDTH)
            .into()
    }

    fn annotation_list<'a>(&'a self, doc: &'a Book, bookmarks: bool) -> Element<'a, Message> {
        let listed: Vec<&Placed> = self
            .notes
            .placed
            .iter()
            .filter(|p| p.is_bookmark() == bookmarks)
            .collect();
        if listed.is_empty() {
            let key = if cfg!(target_os = "macos") {
                "⌘D"
            } else {
                "Ctrl+D"
            };
            return container(small(if bookmarks {
                format!("No bookmarks yet. Press {key} to bookmark a page.")
            } else {
                "No notes yet. Select some text to highlight it or write a note.".to_owned()
            }))
            .padding(8)
            .into();
        }
        let mut chapter = None;
        let mut entries = Column::new().spacing(2).padding(Padding {
            right: 10.0,
            ..Padding::ZERO
        });
        for p in listed {
            let title = match p.range {
                Some((start, _)) => chapter_title(doc, start),
                None => "No longer in this book".to_owned(),
            };
            if chapter.as_ref() != Some(&title) {
                chapter = Some(title.clone());
                entries = entries.push(container(small(title)).padding(Padding {
                    top: 8.0,
                    bottom: 2.0,
                    left: 8.0,
                    right: 0.0,
                }));
            }
            entries = entries.push(annotation_row(p));
        }
        let list = scrollable(entries).height(Length::Shrink);
        column![
            container(list).max_height((self.size.height - 190.0).max(120.0)),
            row![
                space().width(Length::Fill),
                push_button(
                    "Export as Markdown…",
                    Some(Message::ExportNotes(Format::Markdown))
                ),
                push_button("JSON…", Some(Message::ExportNotes(Format::Json))),
            ],
        ]
        .spacing(10)
        .into()
    }

    /// The panel that searches the book.
    pub(super) fn search_panel<'a>(
        &'a self,
        doc: &'a Book,
        colors: Palette,
    ) -> Element<'a, Message> {
        use NotesMessage as M;
        let search = &self.notes.search;
        let field = text_field(
            SEARCH_ID,
            "Search in book",
            &search.query,
            |query| Message::Notes(M::SearchChanged(query)),
            Message::Notes(M::Find(true)),
        );
        let count = match (search.query.trim().is_empty(), search.found.len()) {
            (true, _) => String::new(),
            (_, 0) => "No results".to_owned(),
            (_, 1) => "1 result".to_owned(),
            (_, SEARCH_LIMIT) => format!("First {SEARCH_LIMIT} results"),
            (_, n) => format!("{n} results"),
        };
        let mut chapter = None;
        let mut results = Column::new().spacing(1).padding(Padding {
            right: 10.0,
            ..Padding::ZERO
        });
        for (i, m) in search.found.iter().enumerate() {
            let title = chapter_title(doc, m.start);
            if chapter.as_ref() != Some(&title) {
                chapter = Some(title.clone());
                results = results.push(container(small(title)).padding([6, 8]));
            }
            let spans = iced::widget::rich_text![
                iced::widget::span::<(), _>(m.before.as_str()),
                iced::widget::span(m.text.as_str())
                    .font(ui_font_weight(font::Weight::Semibold))
                    .color(Color::from_rgb8(224, 122, 0)),
                iced::widget::span(m.after.as_str()),
            ]
            .font(ui_font())
            .size(text_size::CALLOUT + 1.0)
            .width(Length::Fill);
            let current = search.current == Some(i);
            results = results.push(
                button(spans)
                    .width(Length::Fill)
                    .padding([5, 8])
                    .on_press(Message::Notes(M::ShowMatch(i)))
                    .style(move |theme: &Theme, status| {
                        let status = if current {
                            button::Status::Hovered
                        } else {
                            status
                        };
                        borderless_button_style(theme, status)
                    }),
            );
        }
        let list: Element<'a, Message> = if search.found.is_empty() {
            space().height(0).into()
        } else {
            container(scrollable(results).height(Length::Shrink))
                .max_height((self.size.height - 200.0).max(120.0))
                .into()
        };
        let arrow = |glyph, forward| {
            button(icon(glyph, 14.0, colors.secondary))
                .padding(4)
                .on_press_maybe(
                    (!search.found.is_empty()).then_some(Message::Notes(M::Find(forward))),
                )
                .style(borderless_button_style)
        };
        column![
            row![
                field,
                arrow(Icon::ChevronLeft, false),
                arrow(Icon::ChevronRight, true),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
            small(count),
            list,
        ]
        .spacing(6)
        .width(PANEL_WIDTH)
        .into()
    }
}

/// The note editor's text field.
const NOTE_ID: &str = "reader-note";

/// The title of the chapter at `at`, or the page of a document with fixed pages.
pub(crate) fn chapter_title(doc: &Book, at: Locator) -> String {
    if doc.paged {
        return format!("Page {}", at.chapter + 1);
    }
    doc.contents_at(at)
        .map_or_else(String::new, |i| doc.contents[i].title.clone())
}

/// A book's annotations as exported: in reading order with their chapters.
pub(crate) fn in_reading_order<'a>(
    doc: &Book,
    annotations: &'a [Annotation],
) -> Vec<(String, &'a Annotation)> {
    let mut entries: Vec<_> = annotations
        .iter()
        .map(|a| (a.start.parse::<Locator>().ok(), a))
        .collect();
    entries.sort_by_key(|(at, a)| (at.is_none(), *at, a.created_at));
    entries
        .into_iter()
        .map(|(at, a)| {
            let title = at.map_or_else(String::new, |at| chapter_title(doc, at));
            (title, a)
        })
        .collect()
}

/// One bookmark or note: click to go there, ✕ to remove it.
fn annotation_row(p: &Placed) -> Element<'_, Message> {
    let a = &p.annotation;
    let sign = if p.is_bookmark() {
        RIBBON
    } else {
        solid(a.color)
    };
    let mut lines = column![plain(if a.text.trim().is_empty() {
        "Picture".to_owned()
    } else {
        excerpt(&a.text, 140)
    })]
    .spacing(3);
    if !a.note.is_empty() {
        lines = lines.push(small(excerpt(&a.note, 200)));
    }
    let content = row![
        container(space().width(4).height(16)).style(move |_| container::Style {
            background: Some(Background::Color(sign)),
            border: Border::default().rounded(2.0),
            ..container::Style::default()
        }),
        lines.width(Length::Fill),
    ]
    .spacing(8);
    let open = button(content)
        .width(Length::Fill)
        .padding([5, 8])
        .on_press_maybe(p.range.map(|(start, _)| Message::GoTo(start)))
        .style(|theme: &Theme, status| button::Style {
            text_color: tokens(theme).label,
            ..borderless_button_style(theme, status)
        });
    let remove = button(plain("✕").size(text_size::CALLOUT))
        .padding([5, 7])
        .on_press(Message::Notes(NotesMessage::Remove(a.id)))
        .style(borderless_button_style);
    row![open, remove].align_y(Alignment::Start).into()
}

/// Messages about annotations and search.
#[derive(Debug, Clone)]
pub enum NotesMessage {
    /// Marks the selection, or changes the marked text the bar is about.
    Mark(MarkKind, MarkColor),
    AddNote,
    Type(text_editor::Action),
    SaveNote,
    CancelNote,
    Remove(AnnotationId),
    /// Brings back what was removed last.
    Undo,
    ToggleBookmark,
    CloseBar,
    ShowTab(Tab),
    OpenSearch,
    SearchChanged(String),
    /// Goes to the next (`true`) or previous match.
    Find(bool),
    ShowMatch(usize),
    ClearSearch,
}

/// The gap between the pointer and what opens beside it.
const GAP: f32 = 14.0;

/// Whether something up to `height` tall goes above `at` instead of below, and how much
/// of its height fits there: below if it fits, else where there is more room.
fn room_beside(at: Point, height: f32, window: f32) -> (bool, f32) {
    let below = window - 8.0 - at.y - GAP;
    let above = at.y - GAP - TOOLBAR;
    if height <= below || below >= above {
        (false, height.min(below))
    } else {
        (true, height.min(above))
    }
}

/// Where something `width` wide goes: beside `at`, inside the window.
fn beside(at: Point, width: f32, above: bool, window: Size) -> (Padding, Alignment) {
    let left = (at.x - width / 2.0).clamp(8.0, (window.width - width - 8.0).max(8.0));
    let offset = Padding {
        left,
        ..Padding::ZERO
    };
    if above {
        let bottom = (window.height - at.y + GAP).max(8.0);
        (Padding { bottom, ..offset }, Alignment::End)
    } else {
        let top = at.y + GAP;
        (Padding { top, ..offset }, Alignment::Start)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, laid_out, laid_out_with, press, sample_book, scrolling};
    use super::NotesMessage as M;
    use super::*;
    use crate::selection::Selection;
    use folio_layout::widget::Pointer;
    use iced::keyboard;

    fn send(reader: &mut Reader, settings: &mut ReaderSettings, message: M) -> Outcome {
        reader.update(Message::Notes(message), settings)
    }

    fn select(reader: &mut Reader, start: Locator, end: Locator) {
        reader.selection = Some(Selection::new(start, end));
    }

    fn texts(reader: &Reader) -> Vec<&str> {
        let placed = reader.notes.placed.iter();
        placed.map(|p| p.annotation.text.as_str()).collect()
    }

    #[test]
    fn popovers_stay_below_the_toolbar() {
        let beside = |y, window| room_beside(Point::new(200.0, y), 340.0, window);
        assert_eq!(beside(100.0, 780.0), (false, 340.0));
        assert_eq!(beside(700.0, 780.0), (true, 340.0));
        // In a low window neither side has room for all of it.
        let (above, room) = beside(250.0, 420.0);
        assert!(above && (room - 184.0).abs() < 0.1);
        let (above, room) = beside(120.0, 420.0);
        assert!(!above && (room - 278.0).abs() < 0.1);
    }

    #[test]
    fn overlapping_highlights_merge_with_their_notes() {
        let (mut reader, mut settings) = laid_out(&[4]);
        let yellow = M::Mark(MarkKind::Highlight, MarkColor::Yellow);
        select(&mut reader, at(0, 0, 0), at(0, 0, 4));
        let first = send(&mut reader, &mut settings, yellow.clone());
        assert!(matches!(&first.edits[..], [Edit::Save(a)] if a.text == "Page"));
        assert!(
            reader.selection.is_none(),
            "the highlight replaces the selection"
        );
        let id = reader.notes.placed[0].annotation.id;
        reader.change(id, &mut Outcome::default(), |a| a.note = "Mine".into());

        // Touching is not overlapping.
        select(&mut reader, at(0, 0, 4), at(0, 0, 5));
        send(&mut reader, &mut settings, yellow);
        assert_eq!(texts(&reader), ["Page", "."]);

        select(&mut reader, at(0, 0, 2), at(0, 1, 4));
        let blue = M::Mark(MarkKind::Underline, MarkColor::Blue);
        let merged = send(&mut reader, &mut settings, blue);
        assert_eq!(texts(&reader), ["Page.\n\nPage"]);
        let a = &reader.notes.placed[0].annotation;
        assert_eq!((a.note.as_str(), a.kind), ("Mine", MarkKind::Underline));
        let deleted = merged.edits.iter().filter(|e| matches!(e, Edit::Delete(_)));
        assert_eq!(deleted.count(), 2);
    }

    #[test]
    fn a_click_on_marked_text_edits_it() {
        let (mut reader, mut settings) = laid_out(&[2]);
        select(&mut reader, at(0, 0, 0), at(0, 0, 4));
        let mark = M::Mark(MarkKind::Highlight, MarkColor::Green);
        send(&mut reader, &mut settings, mark);
        let click = press(&reader, at(0, 0, 2), 0, Point::new(90.0, 60.0));
        reader.update(Message::Pointer(Pointer::Press(click)), &mut settings);
        reader.update(Message::Pointer(Pointer::Release), &mut settings);
        let id = reader.notes.placed[0].annotation.id;
        assert_eq!(reader.notes.bar.and_then(|b| b.target), Some(id));
        assert_eq!(reader.text_to_copy().as_deref(), Some("Page"));

        let pink = M::Mark(MarkKind::Highlight, MarkColor::Pink);
        let outcome = send(&mut reader, &mut settings, pink);
        assert!(matches!(&outcome.edits[..], [Edit::Save(a)] if a.color == MarkColor::Pink));
        assert_eq!(reader.notes.placed.len(), 1);

        // Writing a note, then removing it all and taking that back.
        reader.open_bar(Point::ORIGIN, Some(at(0, 0, 1)));
        send(&mut reader, &mut settings, M::AddNote);
        assert_eq!(reader.typing(), Some(true));
        let paste = text_editor::Edit::Paste(Arc::new("  A thought \n".into()));
        send(
            &mut reader,
            &mut settings,
            M::Type(text_editor::Action::Edit(paste)),
        );
        send(&mut reader, &mut settings, M::SaveNote);
        assert_eq!(reader.notes.placed[0].annotation.note, "A thought");
        let gone = send(&mut reader, &mut settings, M::Remove(id));
        assert_eq!(gone.edits, [Edit::Delete(id)]);
        assert!(reader.notes.placed.is_empty());
        let back = send(&mut reader, &mut settings, M::Undo);
        assert!(matches!(&back.edits[..], [Edit::Save(a)] if a.note == "A thought"));
        assert!(send(&mut reader, &mut settings, M::Undo).edits.is_empty());
    }

    #[test]
    fn bookmarks_belong_to_the_pages_on_screen() {
        let (mut reader, mut settings) = laid_out(&[1, 4]);
        assert!(!reader.is_bookmarked(&settings));
        reader.next(&settings);
        let added = send(&mut reader, &mut settings, M::ToggleBookmark);
        assert!(matches!(&added.edits[..], [Edit::Save(a)]
            if a.kind == MarkKind::Bookmark && a.start == "epub:1/1/0" && a.text == "Page."));
        assert!(reader.is_bookmarked(&settings));
        // Shown on one page, the same place is still bookmarked; others are not.
        settings.two_pages = false;
        assert!(reader.is_bookmarked(&settings));
        reader.next(&settings);
        assert!(!reader.is_bookmarked(&settings));
        settings.two_pages = true;
        reader.previous(&settings);
        reader.next(&settings);
        reader.previous(&settings);
        while !reader.is_bookmarked(&settings) {
            assert!(reader.next(&settings), "the bookmark is on some spread");
        }
        let removed = send(&mut reader, &mut settings, M::ToggleBookmark);
        assert!(matches!(removed.edits[..], [Edit::Delete(_)]));
        assert!(!reader.is_bookmarked(&settings));

        let (mut reader, mut settings) = laid_out_with(&[1, 30], scrolling());
        reader.location = at(1, 3, 0);
        reader.scroll_offset = reader.offset_of(reader.location, &settings).unwrap();
        send(&mut reader, &mut settings, M::ToggleBookmark);
        assert!(reader.is_bookmarked(&settings));
        reader.scroll_offset += 20.0 * 40.0;
        assert!(!reader.is_bookmarked(&settings));
    }

    #[test]
    fn stored_annotations_are_placed_or_corrected() {
        let (reader, _) = laid_out(&[3]);
        let doc = reader.document().unwrap();
        let stored = |start: &str, end: &str, anchor: &str| Annotation {
            id: AnnotationId::new(),
            kind: MarkKind::Highlight,
            color: MarkColor::Yellow,
            start: start.into(),
            end: end.into(),
            text: anchor.into(),
            anchor: anchor.into(),
            note: String::new(),
            created_at: time::OffsetDateTime::UNIX_EPOCH,
        };
        let mut notes = Notes::new(vec![
            stored("epub:0/9/0", "epub:0/9/3", "gone"),
            stored("epub:0/1/0", "epub:0/1/5", "Page."),
            stored("epub:0/7/1", "epub:0/7/6", "Page."),
        ]);
        let corrected = notes.place(doc);
        // Only the one whose text moved is stored again.
        assert_eq!(corrected.len(), 1);
        assert_eq!(corrected[0].start, "epub:0/2/0");
        // Text that is gone keeps its annotation, listed last.
        let ranges: Vec<_> = notes.placed.iter().map(|p| p.range.is_some()).collect();
        assert_eq!(ranges, [true, true, false]);
        assert_eq!(notes.placed[2].annotation.start, "epub:0/9/0");
    }

    #[test]
    fn search_steps_from_the_page_and_wraps_around() {
        let (mut reader, mut settings) = laid_out(&[1, 3, 1]);
        settings.two_pages = false;
        let find = |reader: &mut Reader, settings: &mut ReaderSettings, text: &str| {
            let outcome = send(reader, settings, M::SearchChanged(text.into()));
            assert_eq!(outcome.task.is_some(), !text.is_empty());
            let found = Arc::new(reader.document().unwrap().search(text, SEARCH_LIMIT));
            let ticket = reader.notes.search.ticket;
            // Results of an earlier query arrive late and are ignored.
            reader.search_found(ticket - 1, Arc::default());
            reader.search_found(ticket, found);
        };
        reader.location = at(1, 1, 0);
        find(&mut reader, &mut settings, "PAGE");
        assert_eq!(reader.notes.search.found.len(), 5);
        let mut seen = Vec::new();
        for _ in 0..4 {
            send(&mut reader, &mut settings, M::Find(true));
            seen.push((reader.location.chapter, reader.location.block));
        }
        assert_eq!(seen, [(1, 1), (1, 2), (2, 0), (0, 0)]);
        send(&mut reader, &mut settings, M::Find(false));
        assert_eq!(reader.location.chapter, 2);
        assert!(reader.has_search());
        send(&mut reader, &mut settings, M::ClearSearch);
        assert!(!reader.has_search() && reader.notes.search.found.is_empty());
        assert!(
            send(&mut reader, &mut settings, M::Find(true))
                .task
                .is_none()
        );
    }

    #[test]
    fn typing_keeps_keys_from_the_page() {
        let mut reader = Reader::new(sample_book());
        let settings = ReaderSettings::default();
        let press = |reader: &Reader, key: keyboard::Key, modifiers| {
            let event = keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers,
                text: None,
                repeat: false,
            };
            reader.shortcut(&event, &settings)
        };
        let space = || keyboard::Key::Named(keyboard::key::Named::Space);
        let none = keyboard::Modifiers::empty();
        assert!(matches!(press(&reader, space(), none), Some(Message::Next)));
        assert!(reader.escape_typing().is_none());
        reader.panel = Some(Panel::Search);
        assert!(matches!(reader.escape_typing(), Some(Message::ClosePanel)));
        assert!(press(&reader, space(), none).is_none());
        let g = keyboard::Key::Character("g".into());
        assert!(matches!(
            press(&reader, g, keyboard::Modifiers::COMMAND),
            Some(Message::Notes(M::Find(true)))
        ));
    }

    #[test]
    fn the_end_finishes_a_book_once() {
        let (mut reader, mut settings) = laid_out(&[1, 5]);
        let mut finished = 0;
        for _ in 0..6 {
            finished += usize::from(reader.update(Message::Next, &mut settings).finished);
        }
        assert_eq!(finished, 1);
        // Reading it again finishes it again.
        assert!(
            !reader
                .update(Message::GoTo(at(0, 0, 0)), &mut settings)
                .finished
        );
        for _ in 0..6 {
            finished += usize::from(reader.update(Message::Next, &mut settings).finished);
        }
        assert_eq!(finished, 2);

        let (mut reader, mut settings) = laid_out_with(&[1, 40], scrolling());
        reader.scroll_pending = false;
        assert!(
            !reader
                .update(Message::Scrolled(50.0), &mut settings)
                .finished
        );
        let bottom = reader.section_tops()[1] + reader.layouts[1].as_ref().unwrap().height;
        assert!(
            reader
                .update(Message::Scrolled(bottom), &mut settings)
                .finished
        );
        assert!((reader.progress(&settings) - 1.0).abs() < f32::EPSILON);
    }
}
