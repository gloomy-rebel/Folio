//! Rendering of the main window.

use folio_aqua::book::{book_row, book_tile, cover_image, placeholder_cover};
use folio_aqua::controls::{
    accent_button, check, destructive_button, push_button, search_field, segmented, switch,
    text_field, toolbar_button,
};
use folio_aqua::layout::{empty_state, separator, sidebar, sidebar_item, sidebar_section, toolbar};
use folio_aqua::overlay::{drop_target, menu_heading, menu_item, modal, pull_down, toast};
use folio_aqua::theme::{tokens, ui_font, ui_font_weight, window_background};
use folio_aqua::tokens::{metrics, text_size};
use folio_aqua::window::{has_native_traffic_lights, resize_frame, traffic_lights};
use folio_aqua::{Icon, icon::icon};
use folio_core::export::Format;
use folio_core::{AudioSettings, Book, CollectionId, Goals, Kind, LibraryView, Sort};
use iced::widget::{Column, Row, column, container, mouse_area, row, scrollable, space, text};
use iced::{Alignment, Background, Element, Length, Padding, Theme, font};

use crate::app::{COLLECTION_NAME_ID, Folio, Menu, Message, SEARCH_ID, Sheet, translucent};
use crate::section::Section;

/// A progress ring: a full circle is the goal reached.
fn ring<'a>(progress: f32, size: f32, dark: bool) -> Element<'a, Message> {
    const LENGTH: f32 = 2.0 * std::f32::consts::PI * 40.0;
    let filled = LENGTH * progress.clamp(0.0, 1.0);
    let cap = if progress > 0.0 { "round" } else { "butt" };
    let track = if dark { "#5A5A5F" } else { "#D2D2D7" };
    let document = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="none" stroke-width="11"><circle cx="50" cy="50" r="40" stroke="{track}"/><circle cx="50" cy="50" r="40" stroke="#3B82F6" stroke-linecap="{cap}" stroke-dasharray="{filled} {LENGTH}" transform="rotate(-90 50 50)"/></svg>"##
    );
    iced::widget::svg(iced::widget::svg::Handle::from_memory(
        document.into_bytes(),
    ))
    .width(size)
    .height(size)
    .into()
}

/// Width of sheets.
const SHEET_WIDTH: f32 = 440.0;

fn heading<'a>(content: impl text::IntoFragment<'a>, size: f32) -> text::Text<'a> {
    text(content)
        .size(size)
        .font(ui_font_weight(font::Weight::Semibold))
        .style(|theme: &Theme| text::Style {
            color: Some(tokens(theme).label),
        })
}

fn secondary<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(content)
        .size(text_size::CALLOUT)
        .font(ui_font())
        .style(|theme: &Theme| text::Style {
            color: Some(tokens(theme).secondary_label),
        })
}

fn body<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(content)
        .size(text_size::BODY)
        .font(ui_font())
        .style(|theme: &Theme| text::Style {
            color: Some(tokens(theme).label),
        })
}

/// Makes an area of the title bar drag the window; double-click zooms it.
fn draggable<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    mouse_area(content)
        .on_press(Message::DragWindow)
        .on_double_click(Message::ToggleMaximize)
        .into()
}

fn cover<'a>(
    sizes: &std::collections::HashMap<std::path::PathBuf, (u32, u32)>,
    book: &'a Book,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    match &book.cover {
        Some(path) => cover_image(path, width, height, sizes.get(path).copied()),
        None => placeholder_cover(&book.title, book.author_line(), width, height),
    }
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Epub => "Book",
        Kind::Pdf => "PDF",
        Kind::Audiobook => "Audiobook",
        Kind::Comic => "Comic",
        Kind::Text => "Text",
    }
}

fn status_label(book: &Book) -> String {
    match (book.is_finished(), book.progress) {
        (true, _) => String::from("Finished"),
        (false, None) => String::from("New"),
        (false, Some(p)) => format!("{:.0}%", p * 100.0),
    }
}

fn date_label(at: time::OffsetDateTime) -> String {
    format!("{} {} {}", at.day(), at.month(), at.year())
}

impl Folio {
    /// Application-wide style: transparent background on translucent windows.
    #[allow(clippy::unused_self)]
    pub fn style(&self, theme: &Theme) -> iced::theme::Style {
        iced::theme::Style {
            background_color: window_background(theme, translucent()),
            text_color: tokens(theme).label,
        }
    }

    /// Renders a window: the library or a reader.
    pub fn view(&self, id: iced::window::Id) -> Element<'_, Message> {
        if let Some(listening) = self.player(id) {
            return listening.view(&self.settings.audio).map(Message::Player);
        }
        match self.readers.get(&id) {
            Some(reader) => reader
                .view(&self.settings.reader, self.is_dark())
                .map(move |m| Message::Reader(id, m)),
            None => self.library_view(),
        }
    }

    /// Renders the library window.
    fn library_view(&self) -> Element<'_, Message> {
        let mut screen: Element<'_, Message> =
            row![self.sidebar(), separator(true), self.content()].into();
        screen = column![
            container(screen).height(Length::Fill),
            self.listening.as_ref().map(|listening| {
                listening
                    .mini(self.settings.audio.skip)
                    .map(Message::Player)
            }),
        ]
        .into();

        // Every layer is always present, shown or not, so the library keeps its
        // scroll position while menus, sheets and toasts come and go.
        let right = if self.menu == Some(Menu::Sort) {
            60.0
        } else {
            22.0
        };
        screen = pull_down(
            screen,
            self.menu.map(|menu| self.menu_view(menu)),
            Padding {
                top: 44.0,
                right,
                bottom: 0.0,
                left: 0.0,
            },
            Message::Dismiss,
        );
        screen = modal(
            screen,
            self.sheet.as_ref().map(|sheet| self.sheet_view(sheet)),
            Message::Dismiss,
        );
        screen = drop_target(screen, self.file_hover);
        screen = toast(
            screen,
            self.toast.as_ref().map(|(_, message)| message.as_str()),
        );

        if has_native_traffic_lights() {
            screen
        } else {
            resize_frame(screen, Message::Resize)
        }
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let title_bar: Element<'_, Message> = if has_native_traffic_lights() {
            space()
                .height(metrics::TOOLBAR_HEIGHT)
                .width(Length::Fill)
                .into()
        } else {
            container(traffic_lights(self.window_focused, Message::TrafficLight))
                .height(metrics::TOOLBAR_HEIGHT)
                .width(Length::Fill)
                .padding([0, 20])
                .align_y(Alignment::Center)
                .into()
        };

        let mut items: Column<'_, Message> = column![
            self.sidebar_entry(Section::Home),
            sidebar_section("Library"),
        ]
        .spacing(2);
        for section in Section::LIBRARY {
            items = items.push(self.sidebar_entry(section));
        }

        items = items.push(sidebar_section("My Collections"));
        for collection in &self.collections {
            let id = collection.id;
            items = items.push(
                mouse_area(sidebar_item(
                    Icon::List,
                    &collection.name,
                    self.section == Section::Collection(id),
                    Message::SectionSelected(Section::Collection(id)),
                ))
                .on_right_press(Message::EditCollection(id))
                .on_double_click(Message::EditCollection(id)),
            );
        }
        items = items.push(sidebar_item(
            Icon::Plus,
            "New Collection",
            false,
            Message::NewCollection,
        ));

        let footer = row![
            toolbar_button(Icon::Gear, Some(Message::OpenSettings)),
            space().width(Length::Fill),
            if self.importing > 0 {
                Element::from(secondary("Adding…"))
            } else {
                space().into()
            },
        ]
        .align_y(Alignment::Center)
        .padding([6, 0]);

        sidebar(
            column![
                draggable(title_bar),
                container(search_field(
                    SEARCH_ID,
                    "Search",
                    &self.search,
                    Message::SearchChanged
                ))
                .padding([0, 2]),
                space().height(10),
                scrollable(items)
                    .height(Length::Fill)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new().width(4).scroller_width(4)
                    )),
                footer,
            ]
            .padding([0, 10]),
            translucent(),
        )
    }

    fn sidebar_entry(&self, section: Section) -> Element<'_, Message> {
        sidebar_item(
            section.icon(),
            section.title(),
            self.section == section,
            Message::SectionSelected(section),
        )
    }

    fn content(&self) -> Element<'_, Message> {
        let mut trailing = Row::new().spacing(10).align_y(Alignment::Center);
        if self.section.is_library() {
            trailing = trailing
                .push(segmented(
                    &[
                        (LibraryView::Grid, Icon::Grid),
                        (LibraryView::List, Icon::List),
                    ],
                    self.settings.view,
                    Message::LibraryViewSelected,
                ))
                .push(toolbar_button(
                    Icon::Sort,
                    Some(Message::ToggleMenu(Menu::Sort)),
                ));
        }
        trailing = trailing.push(toolbar_button(
            Icon::Plus,
            Some(Message::ToggleMenu(Menu::Add)),
        ));

        container(column![
            draggable(toolbar(self.section_title(), trailing)),
            self.body(),
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(tokens(theme).content)),
            ..container::Style::default()
        })
        .into()
    }

    fn body(&self) -> Element<'_, Message> {
        if let Some(error) = self.library_error() {
            return empty_state(Icon::Library, "Folio Can't Open Your Library", error, None);
        }

        if self.books.is_empty() {
            if !self.search.trim().is_empty() {
                return empty_state(
                    Icon::Search,
                    "No Results",
                    "No books in this section match your search.",
                    None,
                );
            }
            let copy = self.section.empty();
            let action = matches!(self.section, Section::Home | Section::All)
                .then(|| accent_button("Add Books…", Some(Message::AddFiles)));
            return empty_state(copy.icon, copy.title, copy.message, action);
        }

        match (self.section, self.settings.view) {
            (Section::Home, _) => self.home(),
            (_, LibraryView::Grid) => self.grid(&self.books),
            (_, LibraryView::List) => self.list(),
        }
    }

    fn home(&self) -> Element<'_, Message> {
        let recent = &self.books[..self.books.len().min(12)];
        let mut shelves = Column::new().spacing(4);
        if self.settings.goals.show {
            shelves = shelves.push(self.goals_card());
        }
        if !self.continue_reading.is_empty() {
            shelves = shelves
                .push(container(heading("Continue Reading", text_size::TITLE)).padding([0, 24]))
                .push(self.shelf(&self.continue_reading));
        }
        shelves = shelves
            .push(container(heading("Recently Added", text_size::TITLE)).padding([0, 24]))
            .push(self.shelf(recent));
        scrollable(shelves).height(Length::Fill).into()
    }

    /// Today's reading time, streaks and books finished this year.
    fn goals_card(&self) -> Element<'_, Message> {
        let goals = &self.settings.goals;
        let stats = self.stats;
        let minutes = stats.today_seconds / 60;
        #[allow(clippy::cast_precision_loss)]
        let today = stats.today_seconds as f32 / (goals.daily_minutes.max(1) * 60) as f32;
        #[allow(clippy::cast_precision_loss)]
        let year = stats.finished_this_year as f32 / goals.yearly_books.max(1) as f32;
        let days = |n: u32| match n {
            1 => "1 day".to_owned(),
            n => format!("{n} days"),
        };
        let streak = match (stats.streak, stats.longest_streak) {
            (0, _) => "Read today to start a streak".to_owned(),
            (now, longest) if now < longest => {
                format!("{} in a row · longest {}", days(now), days(longest))
            }
            (now, _) => format!("{} in a row", days(now)),
        };
        let card = row![
            ring(today, 64.0, self.is_dark()),
            column![
                secondary("Today's Reading"),
                heading(
                    format!("{minutes} of {} min", goals.daily_minutes),
                    text_size::TITLE
                ),
                secondary(streak),
            ]
            .spacing(2)
            .width(Length::Fill),
            ring(year, 64.0, self.is_dark()),
            column![
                secondary("Books This Year"),
                heading(
                    format!("{} of {}", stats.finished_this_year, goals.yearly_books),
                    text_size::TITLE
                ),
                secondary(if year >= 1.0 {
                    "Goal reached"
                } else {
                    "finished"
                }),
            ]
            .spacing(2)
            .width(Length::Fill),
            push_button("Goals…", Some(Message::OpenGoals)),
        ]
        .spacing(16)
        .align_y(Alignment::Center);
        container(
            container(card)
                .padding([14, 18])
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(tokens(theme).recessed)),
                    border: iced::Border::default().rounded(12.0),
                    ..container::Style::default()
                }),
        )
        .padding(Padding {
            top: 4.0,
            bottom: 14.0,
            left: 24.0,
            right: 24.0,
        })
        .into()
    }

    fn goals_sheet(&self) -> Element<'_, Message> {
        let goals = &self.settings.goals;
        let stepper = |label,
                       value: u32,
                       unit: String,
                       step: u32,
                       range: std::ops::RangeInclusive<u32>,
                       set: fn(u32) -> Message| {
            let less = (value > *range.start())
                .then(|| set(value.saturating_sub(step).max(*range.start())));
            let more = (value < *range.end()).then(|| set((value + step).min(*range.end())));
            row![
                body(label).width(Length::Fill),
                push_button("−", less),
                container(body(format!("{value} {unit}"))).center_x(90),
                push_button("+", more),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
        };
        column![
            heading("Reading Goals", text_size::TITLE),
            stepper(
                "Read every day",
                goals.daily_minutes,
                "min".into(),
                5,
                Goals::MINUTES,
                Message::SetDailyMinutes
            ),
            stepper(
                "Finish this year",
                goals.yearly_books,
                if goals.yearly_books == 1 {
                    "book"
                } else {
                    "books"
                }
                .into(),
                1,
                Goals::BOOKS,
                Message::SetYearlyBooks
            ),
            secondary(
                "Time counts while a book is in front and in use, or an audiobook is playing. A day counts towards \
                 your streak from one minute of reading."
            ),
            check("Show goals on Home", goals.show, Message::SetShowGoals),
            row![
                space().width(Length::Fill),
                accent_button("Done", Some(Message::Dismiss))
            ],
        ]
        .spacing(16)
        .into()
    }

    fn grid<'a>(&'a self, books: &'a [Book]) -> Element<'a, Message> {
        scrollable(self.shelf(books)).height(Length::Fill).into()
    }

    /// Wrapping rows of book tiles.
    fn shelf<'a>(&'a self, books: &'a [Book]) -> Element<'a, Message> {
        let tiles = books.iter().map(|book| {
            let progress = if book.is_finished() {
                Some(1.0)
            } else {
                // Read to the end but marked unread: not finished.
                book.progress.map(|p| p.min(0.99))
            };
            mouse_area(book_tile(
                cover(
                    &self.cover_sizes,
                    book,
                    metrics::COVER_WIDTH,
                    metrics::COVER_HEIGHT,
                ),
                &book.title,
                book.author_line(),
                progress,
                Message::OpenBook(book.id),
            ))
            .on_right_press(Message::ShowInfo(book.id))
            .into()
        });

        container(
            Row::with_children(tiles)
                .spacing(28)
                .wrap()
                .vertical_spacing(28),
        )
        .padding(Padding {
            top: 8.0,
            right: 24.0,
            bottom: 32.0,
            left: 24.0,
        })
        .width(Length::Fill)
        .into()
    }

    fn list(&self) -> Element<'_, Message> {
        let header = row![
            space().width(28),
            secondary("Title").width(Length::FillPortion(5)),
            secondary("Kind").width(Length::FillPortion(1)),
            secondary("Status").width(Length::FillPortion(1)),
        ]
        .spacing(14)
        .padding([0, 12]);

        let rows = self.books.iter().map(|book| {
            let selected =
                matches!(&self.sheet, Some(Sheet::Info { book: b, .. }) if b.id == book.id);
            mouse_area(book_row(
                cover(&self.cover_sizes, book, 28.0, 42.0),
                &book.title,
                book.author_line(),
                kind_label(book.kind),
                status_label(book),
                selected,
                Message::OpenBook(book.id),
            ))
            .on_right_press(Message::ShowInfo(book.id))
            .into()
        });

        column![
            container(header).padding([0, 16]),
            container(separator(false)).padding([4, 28]),
            scrollable(
                container(Column::with_children(rows).spacing(2)).padding(Padding {
                    top: 0.0,
                    right: 16.0,
                    bottom: 24.0,
                    left: 16.0,
                })
            )
            .height(Length::Fill),
        ]
        .into()
    }

    fn menu_view(&self, menu: Menu) -> Element<'_, Message> {
        match menu {
            Menu::Sort => {
                let mut items = column![menu_heading("Sort By")].width(160);
                for sort in Sort::ALL {
                    items = items.push(menu_item(
                        sort.label(),
                        self.settings.sort == sort,
                        Some(Message::SortSelected(sort)),
                    ));
                }
                items.into()
            }
            Menu::Add => column![
                menu_item("Add Files…", false, Some(Message::AddFiles)),
                menu_item("Add Folder…", false, Some(Message::AddFolder)),
                menu_item("New Collection", false, Some(Message::NewCollection)),
                menu_item("Settings…", false, Some(Message::OpenSettings)),
            ]
            .width(180)
            .into(),
        }
    }

    fn sheet_view<'a>(&'a self, sheet: &'a Sheet) -> Element<'a, Message> {
        let content = match sheet {
            Sheet::Info {
                book,
                collections,
                confirm_remove,
                notes,
            } => self.info_sheet(book, collections, confirm_remove.then_some(*notes)),
            Sheet::Collection { id, name } => self.collection_sheet(*id, name),
            Sheet::Settings => self.settings_sheet(),
            Sheet::Goals => self.goals_sheet(),
        };
        container(content).width(SHEET_WIDTH).into()
    }

    fn info_sheet<'a>(
        &'a self,
        book: &'a Book,
        in_collections: &'a std::collections::HashSet<CollectionId>,
        removing: Option<usize>,
    ) -> Element<'a, Message> {
        let mut facts = column![
            heading(book.title.as_str(), text_size::TITLE),
            body(book.author_line()),
            space().height(6),
            secondary(format!(
                "{} · Added {}",
                kind_label(book.kind),
                date_label(book.added_at)
            )),
        ]
        .spacing(3);
        if let Some(publisher) = &book.publisher {
            facts = facts.push(secondary(publisher.as_str()));
        }
        if let Some(language) = &book.language {
            facts = facts.push(secondary(format!("Language: {language}")));
        }

        let mut membership = column![heading("Collections", text_size::BODY)].spacing(6);
        if self.collections.is_empty() {
            membership = membership.push(secondary(
                "No collections yet. Use “New Collection” in the sidebar.",
            ));
        }
        for collection in &self.collections {
            let id = collection.id;
            membership = membership.push(check(
                &collection.name,
                in_collections.contains(&id),
                move |v| Message::SetInCollection(id, v),
            ));
        }

        let footer: Element<'a, Message> = if let Some(notes) = removing {
            let consequence = if book.managed {
                "Its copy in the Folio library folder will be deleted."
            } else {
                "The original file will not be deleted."
            };
            column![
                body(format!("Remove “{}” from your library?", book.title)),
                secondary(consequence),
                (notes > 0).then(|| {
                    secondary(format!(
                        "Its {} will be deleted too.",
                        match notes {
                            1 => "highlight, note or bookmark".to_owned(),
                            n => format!("{n} highlights, notes and bookmarks"),
                        }
                    ))
                }),
                row![
                    (notes > 0).then(|| push_button(
                        "Export Notes…",
                        Some(Message::ExportNotes(book.id, Format::Markdown))
                    )),
                    space().width(Length::Fill),
                    push_button("Cancel", Some(Message::RequestRemove(false))),
                    destructive_button("Remove", Some(Message::ConfirmRemove)),
                ]
                .spacing(8),
            ]
            .spacing(8)
            .into()
        } else {
            row![
                destructive_button("Remove from Library…", Some(Message::RequestRemove(true))),
                space().width(Length::Fill),
                accent_button("Done", Some(Message::Dismiss)),
            ]
            .into()
        };

        column![
            row![
                cover(&self.cover_sizes, book, 100.0, 150.0),
                facts.width(Length::Fill)
            ]
            .spacing(18),
            separator(false),
            column![
                check("Want to Read", book.want_to_read, Message::SetWantToRead),
                check("Finished", book.is_finished(), Message::SetFinished),
            ]
            .spacing(8),
            membership,
            separator(false),
            footer,
        ]
        .spacing(16)
        .into()
    }

    #[allow(clippy::unused_self)]
    fn collection_sheet<'a>(
        &'a self,
        id: Option<CollectionId>,
        name: &'a str,
    ) -> Element<'a, Message> {
        let save = (!name.trim().is_empty()).then_some(Message::SaveCollection);
        let mut buttons = Row::new().spacing(8);
        if let Some(id) = id {
            buttons = buttons.push(destructive_button(
                "Delete Collection",
                Some(Message::DeleteCollection(id)),
            ));
        }
        buttons = buttons
            .push(space().width(Length::Fill))
            .push(push_button("Cancel", Some(Message::Dismiss)))
            .push(accent_button(
                if id.is_some() { "Save" } else { "Create" },
                save,
            ));

        column![
            heading(
                if id.is_some() {
                    "Edit Collection"
                } else {
                    "New Collection"
                },
                text_size::TITLE
            ),
            text_field(
                COLLECTION_NAME_ID,
                "Collection name",
                name,
                Message::CollectionNameChanged,
                Message::SaveCollection,
            ),
            secondary("Deleting a collection keeps its books in your library."),
            buttons,
        ]
        .spacing(14)
        .into()
    }

    fn settings_sheet(&self) -> Element<'_, Message> {
        let watch_folder: Element<'_, Message> = match &self.settings.watch_folder {
            Some(folder) => row![
                icon(Icon::Folder, 16.0, iced::Color::BLACK).style(|theme: &Theme, _| {
                    iced::widget::svg::Style {
                        color: Some(tokens(theme).accent),
                    }
                }),
                body(folder.display().to_string()).width(Length::Fill),
                push_button("Change…", Some(Message::ChooseWatchFolder)),
                push_button("Clear", Some(Message::ClearWatchFolder)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
            None => row![
                secondary("None").width(Length::Fill),
                push_button("Choose…", Some(Message::ChooseWatchFolder)),
            ]
            .align_y(Alignment::Center)
            .into(),
        };

        column![
            heading("Settings", text_size::TITLE),
            column![
                switch(
                    "Copy books into the Folio library",
                    self.settings.copy_to_library,
                    Message::SetCopyToLibrary
                ),
                secondary(
                    "When off, Folio reads books from where they are and never moves or deletes them."
                ),
            ]
            .spacing(4),
            column![
                heading("Auto-Import Folder", text_size::BODY),
                watch_folder,
                secondary("Books saved to this folder are added to your library automatically."),
            ]
            .spacing(6),
            row![
                body("Skip in audiobooks").width(Length::Fill),
                iced::widget::Row::with_children(AudioSettings::SKIPS.map(|seconds| {
                    let label = if seconds == 15 { "15 s" } else { "30 s" };
                    if self.settings.audio.skip == seconds {
                        accent_button(label, Some(Message::SetSkip(seconds)))
                    } else {
                        push_button(label, Some(Message::SetSkip(seconds)))
                    }
                }))
                .spacing(6),
            ]
            .align_y(Alignment::Center),
            column![
                switch(
                    "Show reading goals on Home",
                    self.settings.goals.show,
                    Message::SetShowGoals
                ),
                secondary("Reading time is measured and kept on this computer only."),
            ]
            .spacing(4),
            self.dictionaries_settings(),
            column![
                heading("Library Location", text_size::BODY),
                secondary(self.paths.data_dir.display().to_string()),
            ]
            .spacing(6),
            row![
                space().width(Length::Fill),
                accent_button("Done", Some(Message::Dismiss))
            ],
        ]
        .spacing(18)
        .into()
    }
}

impl Folio {
    fn dictionaries_settings(&self) -> Element<'_, Message> {
        let rows = &self.dictionaries.rows;
        let mut list = column![].spacing(6);
        for (i, row) in rows.iter().enumerate() {
            let words = row
                .words
                .map_or_else(String::new, |n| format!("{} words", group_digits(n)));
            list = list.push(
                row![
                    column![body(row.name.as_str()), secondary(words)]
                        .spacing(1)
                        .width(Length::Fill),
                    push_button("↑", (i > 0).then_some(Message::MoveDictionary(i, true))),
                    push_button(
                        "↓",
                        (i + 1 < rows.len()).then_some(Message::MoveDictionary(i, false))
                    ),
                    push_button("Remove", Some(Message::RemoveDictionary(i))),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let note = if rows.is_empty() {
            "Folio doesn't come with a dictionary. Add a free StarDict dictionary: its .ifo \
             file, or a .zip or .tar.gz archive of it."
        } else {
            "Look Up searches these dictionaries in this order, on this computer only."
        };
        column![
            row![
                heading("Dictionaries", text_size::BODY).width(Length::Fill),
                push_button("Add Dictionary…", Some(Message::AddDictionary)),
            ]
            .align_y(Alignment::Center),
            list,
            secondary(note),
        ]
        .spacing(6)
        .into()
    }
}

/// 147306 → "147,306".
fn group_digits(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_labels() {
        let mut book = Book {
            id: folio_core::BookId::new(),
            hash: String::new(),
            kind: Kind::Epub,
            title: "T".into(),
            authors: vec![],
            language: None,
            identifier: None,
            publisher: None,
            path: "/x".into(),
            managed: false,
            cover: None,
            added_at: time::OffsetDateTime::UNIX_EPOCH,
            last_opened_at: None,
            finished_at: None,
            want_to_read: false,
            progress: None,
            location: None,
        };
        assert_eq!(status_label(&book), "New");
        book.progress = Some(0.426);
        assert_eq!(status_label(&book), "43%");
        book.finished_at = Some(time::OffsetDateTime::UNIX_EPOCH);
        assert_eq!(status_label(&book), "Finished");
        assert_eq!(
            date_label(time::OffsetDateTime::UNIX_EPOCH),
            "1 January 1970"
        );
    }
}
