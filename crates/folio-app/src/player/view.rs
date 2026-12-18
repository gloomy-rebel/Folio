//! Drawing the player window and the bar in the library.

use std::time::Duration;

use folio_aqua::book::{cover_image, fit_cover, placeholder_cover};
use folio_aqua::controls::{
    borderless_button_style, push_button, push_button_style, segmented, slider, text_field,
    toolbar_button,
};
use folio_aqua::icon::Icon;
use folio_aqua::layout::separator;
use folio_aqua::overlay::{menu_heading, menu_item, popover};
use folio_aqua::theme::{tokens, ui_font, ui_font_weight};
use folio_aqua::tokens::text_size;
use folio_aqua::window::{resize_frame, traffic_lights};
use folio_core::export::Format;
use folio_core::{Annotation, AudioSettings};
use iced::widget::{
    Column, button, column, container, mouse_area, responsive, row, scrollable, space, stack, text,
};
use iced::{Alignment, Background, Border, Element, Length, Padding, Size, Theme, font};

use super::{
    CHAPTERS_ID, Listening, Message, NOTE_ID, Popover, SPEEDS, Sleep, Tab, clock, draws_lights,
    length, parse, speed_label,
};

/// Height of a row in the list of chapters.
pub const CHAPTER_ROW: f32 = 34.0;
const TOOLBAR: f32 = 52.0;
const PANEL: f32 = 320.0;
/// Narrower windows show the side panel in place of the cover.
const WIDE: f32 = 700.0;
/// Height of everything below the cover.
const CONTROLS: f32 = 300.0;
/// Buttons for common speeds.
const PRESETS: [(&str, f32); 6] = [
    ("0.75×", 0.75),
    ("1×", 1.0),
    ("1.25×", 1.25),
    ("1.5×", 1.5),
    ("1.75×", 1.75),
    ("2×", 2.0),
];

fn label<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(content)
        .size(text_size::BODY)
        .font(ui_font())
        .style(|theme: &Theme| text::Style {
            color: Some(tokens(theme).label),
        })
}

fn small<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    text(content)
        .size(text_size::CALLOUT)
        .font(ui_font())
        .style(|theme: &Theme| text::Style {
            color: Some(tokens(theme).secondary_label),
        })
}

fn bold<'a>(content: impl text::IntoFragment<'a>, size: f32) -> text::Text<'a> {
    label(content)
        .size(size)
        .font(ui_font_weight(font::Weight::Semibold))
}

/// A round button with an icon of `size`.
fn control<'a>(glyph: Icon, size: f32, message: Option<Message>) -> Element<'a, Message> {
    let enabled = message.is_some();
    let picture = iced::widget::svg(glyph.handle())
        .width(size)
        .height(size)
        .style(move |theme: &Theme, _| {
            let t = tokens(theme);
            iced::widget::svg::Style {
                color: Some(t.solid(if enabled { t.label } else { t.tertiary_label })),
            }
        });
    button(container(picture).center(Length::Fill))
        .width(size + 18.0)
        .height(size + 18.0)
        .padding(0)
        .on_press_maybe(message)
        .style(borderless_button_style)
        .into()
}

/// A skip button, with the seconds inside the arrow.
fn skip<'a>(forward: bool, seconds: u32, size: f32, enabled: bool) -> Element<'a, Message> {
    let glyph = if forward {
        Icon::SkipForward
    } else {
        Icon::SkipBack
    };
    let number = label(seconds.to_string())
        .size(size * 0.31)
        .font(ui_font_weight(font::Weight::Bold));
    stack![
        control(glyph, size, enabled.then_some(Message::Skip(forward))),
        container(number)
            .center(Length::Fill)
            .padding(Padding::ZERO.top(size * 0.08)),
    ]
    .width(size + 18.0)
    .height(size + 18.0)
    .into()
}

fn play_button<'a>(playing: bool, size: f32, enabled: bool) -> Element<'a, Message> {
    let glyph = if playing { Icon::Pause } else { Icon::Play };
    control(glyph, size, enabled.then_some(Message::Toggle))
}

fn thin() -> scrollable::Direction {
    scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(4).scroller_width(4))
}

/// A line that is cut off rather than wrapped.
fn one_line(content: text::Text<'_>) -> Element<'_, Message> {
    container(content.wrapping(text::Wrapping::None))
        .clip(true)
        .into()
}

impl Listening {
    /// The player window.
    pub fn view(&self, settings: &AudioSettings) -> Element<'_, Message> {
        let skip = settings.skip;
        let volume = settings.volume;
        let content = responsive(move |size| self.content(size, skip, volume));
        let content = container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(tokens(theme).content)),
                ..container::Style::default()
            });
        let screen = popover(
            content,
            self.popover.map(|popover| match popover {
                Popover::Speed => self.speed_panel(),
                Popover::Sleep => self.sleep_panel(),
            }),
            Alignment::End,
            Padding {
                top: TOOLBAR - 6.0,
                right: 16.0,
                ..Padding::ZERO
            },
            Message::Dismiss,
        );
        if draws_lights() {
            resize_frame(screen, Message::ResizeWindow)
        } else {
            screen
        }
    }

    fn content(&self, size: Size, skip: u32, volume: f32) -> Element<'_, Message> {
        let controls = self.controls(skip, volume);
        let body: Element<'_, Message> = if !self.panel {
            self.stage(size, controls)
        } else if size.width >= WIDE {
            let stage = Size::new(size.width - PANEL, size.height);
            row![
                self.stage(stage, controls),
                separator(true),
                container(self.side_panel()).width(PANEL),
            ]
            .into()
        } else {
            column![
                container(self.side_panel()).height(Length::Fill),
                separator(false),
                container(controls).padding([8, 24]).center_x(Length::Fill),
            ]
            .into()
        };
        column![self.toolbar(), body].into()
    }

    fn toolbar(&self) -> Element<'_, Message> {
        let leading: Element<'_, Message> = if draws_lights() {
            container(traffic_lights(self.focused, Message::TrafficLight))
                .padding([0, 18])
                .into()
        } else {
            space().width(72).into()
        };
        let sleep = match self.sleep {
            Sleep::Off => None,
            Sleep::After(left) => Some(clock(left)),
            Sleep::Chapter => Some("Chapter".to_owned()),
        };
        let speed = button(label(speed_label(self.speed)))
            .padding([5, 8])
            .on_press(Message::TogglePopover(Popover::Speed))
            .style(borderless_button_style);
        let bar = row![
            leading,
            toolbar_button(Icon::Library, Some(Message::ShowLibrary)),
            space().width(Length::Fill),
            sleep.map(small),
            toolbar_button(Icon::Moon, Some(Message::TogglePopover(Popover::Sleep))),
            speed,
            toolbar_button(
                Icon::Bookmark,
                self.player.is_some().then_some(Message::AddBookmark)
            ),
            toolbar_button(Icon::List, Some(Message::TogglePanel)),
            space().width(8),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .height(TOOLBAR);
        mouse_area(bar)
            .on_press(Message::Drag)
            .on_double_click(Message::ToggleMaximize)
            .into()
    }

    fn cover(&self, side: f32) -> Element<'_, Message> {
        match (&self.cover, &self.book.cover) {
            (Some(cover), _) => {
                let (width, height) = fit_cover(side, side, Some(cover.size));
                iced::widget::image(&cover.image)
                    .width(width)
                    .height(height)
                    .content_fit(iced::ContentFit::Fill)
                    .border_radius(8.0)
                    .into()
            }
            (None, Some(path)) => {
                let picture = iced::widget::image(path.as_path())
                    .height(side)
                    .content_fit(iced::ContentFit::Contain)
                    .border_radius(8.0);
                container(picture).max_width(side).into()
            }
            (None, None) => {
                placeholder_cover(&self.book.title, self.book.author_line(), side * 0.72, side)
            }
        }
    }

    /// The cover above the controls.
    fn stage<'a>(&'a self, size: Size, controls: Element<'a, Message>) -> Element<'a, Message> {
        let cover = (size.width - 64.0)
            .min(size.height - TOOLBAR - CONTROLS)
            .clamp(80.0, 440.0);
        column![
            container(self.cover(cover)).center(Length::Fill),
            container(controls)
                .padding(Padding {
                    top: 0.0,
                    right: 32.0,
                    bottom: 24.0,
                    left: 32.0,
                })
                .center_x(Length::Fill),
        ]
        .width(Length::Fill)
        .into()
    }

    fn controls(&self, skip_by: u32, volume: f32) -> Element<'_, Message> {
        let ready = self.player.is_some();
        let (start, end) = self.chapter_range();
        let chapter = end.saturating_sub(start);
        let within = self.status.position.saturating_sub(start);
        let part = within.as_secs_f32() / chapter.as_secs_f32().max(0.001);
        let part = self.scrub.unwrap_or(part).clamp(0.0, 1.0);
        let within = chapter.mul_f32(part);

        let status: Element<'_, Message> = if let Some(error) = &self.error {
            text(error.as_str())
                .size(text_size::CALLOUT)
                .font(ui_font())
                .align_x(Alignment::Center)
                .color(iced::Color::from_rgb8(0xE0, 0x3E, 0x36))
                .into()
        } else if ready {
            one_line(small(self.chapter_title()))
        } else {
            small("Opening…").into()
        };
        let titles = column![
            one_line(bold(self.book.title.as_str(), text_size::TITLE)),
            one_line(small(self.book.author_line())),
            space().height(4),
            status,
        ]
        .spacing(2)
        .align_x(Alignment::Center);

        let left = self
            .audio
            .duration()
            .saturating_sub(self.status.position)
            .div_f32(self.speed);
        let left = match (ready, self.speed_is_normal()) {
            (false, _) => String::new(),
            (true, true) => format!("{} left", length(left)),
            (true, false) => format!("{} left at {}", length(left), speed_label(self.speed)),
        };
        let times = row![
            small(clock(within)),
            space().width(Length::Fill),
            small(left),
            space().width(Length::Fill),
            small(format!("−{}", clock(chapter.saturating_sub(within)))),
        ];
        let timeline =
            column![slider(part, Message::Scrub, Some(Message::Scrubbed)), times].spacing(2);

        let several = self.audio.chapters.len() > 1;
        let chapter_button = |glyph, next| {
            control(
                glyph,
                22.0,
                (ready && several).then_some(Message::Chapter(next)),
            )
        };
        let buttons = row![
            chapter_button(Icon::Previous, false),
            skip(false, skip_by, 32.0, ready),
            play_button(self.status.playing, 44.0, ready),
            skip(true, skip_by, 32.0, ready),
            chapter_button(Icon::Next, true),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let sound = |glyph: Icon| {
            iced::widget::svg(glyph.handle())
                .width(16)
                .height(16)
                .style(|theme: &Theme, _| {
                    let t = tokens(theme);
                    iced::widget::svg::Style {
                        color: Some(t.solid(t.secondary_label)),
                    }
                })
        };
        let volume = row![
            sound(Icon::Quiet),
            slider(volume, Message::SetVolume, Some(Message::SaveVolume)),
            sound(Icon::Loud),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(220);

        column![titles, timeline, buttons, volume]
            .spacing(12)
            .align_x(Alignment::Center)
            .max_width(480)
            .into()
    }

    fn speed_is_normal(&self) -> bool {
        (self.speed - 1.0).abs() < 0.001
    }

    fn speed_panel(&self) -> Element<'_, Message> {
        let (slowest, fastest) = (*SPEEDS.start(), *SPEEDS.end());
        let span = fastest - slowest;
        let presets = PRESETS
            .chunks(3)
            .map(|line| {
                iced::widget::Row::with_children(line.iter().map(|&(name, speed)| {
                    button(label(name).width(Length::Fill).align_x(Alignment::Center))
                        .width(Length::Fill)
                        .padding([4, 0])
                        .on_press(Message::SetSpeed(speed))
                        .style(push_button_style)
                        .into()
                }))
                .spacing(6)
                .into()
            })
            .collect::<Vec<_>>();
        column![
            row![
                bold("Speed", text_size::BODY),
                space().width(Length::Fill),
                label(speed_label(self.speed)),
            ],
            slider(
                (self.speed - slowest) / span,
                move |part| Message::SetSpeed(slowest + part * span),
                None
            ),
            Column::with_children(presets).spacing(6),
        ]
        .spacing(10)
        .width(222)
        .into()
    }

    fn sleep_panel(&self) -> Element<'_, Message> {
        const LABELS: [&str; 7] = [
            "5 minutes",
            "10 minutes",
            "15 minutes",
            "20 minutes",
            "30 minutes",
            "45 minutes",
            "60 minutes",
        ];
        let mut items = column![
            menu_heading("Stop Playing After"),
            menu_item(
                "Off",
                self.sleep == Sleep::Off,
                Some(Message::SetSleep(Sleep::Off))
            ),
        ]
        .width(190);
        for (name, minutes) in LABELS.into_iter().zip(Sleep::MINUTES) {
            let sleep = Sleep::After(Duration::from_secs(minutes * 60));
            items = items.push(menu_item(name, false, Some(Message::SetSleep(sleep))));
        }
        items
            .push(menu_item(
                "End of chapter",
                self.sleep == Sleep::Chapter,
                Some(Message::SetSleep(Sleep::Chapter)),
            ))
            .into()
    }

    fn side_panel(&self) -> Element<'_, Message> {
        let title = match self.tab {
            Tab::Chapters => "Chapters",
            Tab::Bookmarks => "Bookmarks",
        };
        let header = row![
            bold(title, text_size::TITLE),
            space().width(Length::Fill),
            segmented(
                &[
                    (Tab::Chapters, Icon::List),
                    (Tab::Bookmarks, Icon::Bookmark)
                ],
                self.tab,
                Message::ShowTab,
            ),
        ]
        .align_y(Alignment::Center);
        let list = match self.tab {
            Tab::Chapters => self.chapter_list(),
            Tab::Bookmarks => self.bookmark_list(),
        };
        column![container(header).padding([4, 16]), list]
            .spacing(6)
            .into()
    }

    fn chapter_list(&self) -> Element<'_, Message> {
        let current = self.chapter();
        let rows = self.audio.chapters.iter().enumerate().map(|(i, chapter)| {
            let playing = i == current;
            let title = if playing {
                bold(chapter.title.as_str(), text_size::BODY).style(|theme: &Theme| text::Style {
                    color: Some(tokens(theme).accent),
                })
            } else {
                label(chapter.title.as_str())
            };
            let length = self.audio.chapter_end(i).saturating_sub(chapter.start);
            button(
                row![
                    container(one_line(title)).width(Length::Fill),
                    small(clock(length)),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .height(Length::Fill),
            )
            .height(CHAPTER_ROW)
            .width(Length::Fill)
            .padding([0, 8])
            .on_press(Message::GoTo(chapter.start))
            .style(borderless_button_style)
            .into()
        });
        scrollable(Column::with_children(rows).padding(Padding {
            right: 12.0,
            left: 8.0,
            bottom: 12.0,
            top: 0.0,
        }))
        .id(CHAPTERS_ID)
        .direction(thin())
        .height(Length::Fill)
        .into()
    }

    fn bookmark_list(&self) -> Element<'_, Message> {
        if self.bookmarks.is_empty() {
            return container(small(
                "No bookmarks yet. Press the bookmark button to remember a place.",
            ))
            .padding([8, 16])
            .into();
        }
        let rows = self.bookmarks.iter().map(|b| self.bookmark(b));
        let export = row![
            space().width(Length::Fill),
            small("Export"),
            push_button("Markdown…", Some(Message::ExportNotes(Format::Markdown))),
            push_button("JSON…", Some(Message::ExportNotes(Format::Json))),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding([10, 16]);
        column![
            scrollable(Column::with_children(rows).spacing(2).padding(Padding {
                right: 12.0,
                left: 8.0,
                ..Padding::ZERO
            }))
            .direction(thin())
            .height(Length::Fill),
            separator(false),
            export,
        ]
        .into()
    }

    fn bookmark<'a>(&'a self, bookmark: &'a Annotation) -> Element<'a, Message> {
        let at = parse(&bookmark.start).unwrap_or_default();
        let chapter = self
            .audio
            .chapters
            .get(self.audio.chapter_at(at))
            .map_or("", |c| c.title.as_str());
        let writing = self.editor.as_ref().filter(|(id, _)| *id == bookmark.id);
        let mut lines =
            column![bold(clock(at), text_size::BODY), one_line(small(chapter))].spacing(2);
        if writing.is_none() && !bookmark.note.is_empty() {
            lines = lines.push(label(bookmark.note.as_str()));
        }
        let open = button(lines.width(Length::Fill))
            .width(Length::Fill)
            .padding([6, 8])
            .on_press(Message::GoTo(at))
            .style(borderless_button_style);
        let line = row![
            open,
            toolbar_button(Icon::Pencil, Some(Message::EditNote(bookmark.id))),
            toolbar_button(Icon::Close, Some(Message::RemoveBookmark(bookmark.id))),
        ]
        .align_y(Alignment::Start);
        match writing {
            Some((_, note)) => column![
                line,
                container(text_field(
                    NOTE_ID,
                    "Note",
                    note,
                    Message::NoteChanged,
                    Message::SaveNote
                ))
                .padding([2, 8]),
            ]
            .into(),
            None => line.into(),
        }
    }

    /// The bar at the bottom of the library.
    pub fn mini(&self, skip_by: u32) -> Element<'_, Message> {
        let ready = self.player.is_some();
        let cover = match &self.book.cover {
            Some(path) => cover_image(path, 40.0, 40.0, self.cover.as_ref().map(|c| c.size)),
            None => placeholder_cover(&self.book.title, String::new(), 28.0, 40.0),
        };
        let line = match &self.error {
            Some(error) => error.as_str(),
            None => self.chapter_title(),
        };
        let titles = column![
            one_line(bold(self.book.title.as_str(), text_size::BODY)),
            one_line(small(line)),
        ]
        .spacing(2);
        let open = button(
            row![cover, titles.width(Length::Fill)]
                .spacing(12)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([4, 6])
        .on_press(Message::Show)
        .style(borderless_button_style);
        let left = self.audio.duration().saturating_sub(self.status.position);
        let bar = row![
            open,
            ready.then(|| small(format!("−{}", clock(left)))),
            skip(false, skip_by, 22.0, ready),
            play_button(self.status.playing, 26.0, ready),
            skip(true, skip_by, 22.0, ready),
            toolbar_button(Icon::Close, Some(Message::Close)),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .padding([6, 14]);
        column![
            separator(false),
            container(bar).style(|theme: &Theme| container::Style {
                background: Some(Background::Color(tokens(theme).content)),
                border: Border::default(),
                ..container::Style::default()
            })
        ]
        .into()
    }
}
