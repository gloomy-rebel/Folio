//! The main window: state, messages, update and view.

use folio_aqua::controls::{search_field, segmented, toolbar_button};
use folio_aqua::layout::{empty_state, separator, sidebar, sidebar_item, sidebar_section, toolbar};
use folio_aqua::theme::{tokens, window_background};
use folio_aqua::window::{TrafficLight, has_native_traffic_lights, resize_frame, traffic_lights};
use folio_aqua::{Icon, tokens::metrics};
use iced::theme::Mode;
use iced::widget::{Column, column, container, mouse_area, row, space};
use iced::{Background, Element, Length, Subscription, Task, Theme, keyboard, system, window};

use crate::section::Section;

/// Id of the sidebar search field, for keyboard focus.
const SEARCH_ID: &str = "library-search";

/// Grid or list presentation of the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryView {
    #[default]
    Grid,
    List,
}

/// Application state.
#[derive(Debug, Default)]
pub struct Folio {
    appearance: Mode,
    section: Section,
    library_view: LibraryView,
    search: String,
    window_focused: bool,
}

/// Application messages.
#[derive(Debug, Clone)]
pub enum Message {
    AppearanceChanged(Mode),
    SectionSelected(Section),
    LibraryViewSelected(LibraryView),
    SearchChanged(String),
    FocusSearch,
    WindowFocusChanged(bool),
    DragWindow,
    ToggleMaximize,
    TrafficLight(TrafficLight),
    Resize(window::Direction),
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

impl Folio {
    /// Creates the initial state and asks the OS for its appearance.
    pub fn new() -> (Self, Task<Message>) {
        (
            Self {
                window_focused: true,
                ..Self::default()
            },
            system::theme().map(Message::AppearanceChanged),
        )
    }

    /// Window title.
    pub fn title(&self) -> String {
        format!("Folio — {}", self.section.title())
    }

    /// The current theme.
    pub fn theme(&self) -> Theme {
        folio_aqua::theme::theme(self.appearance)
    }

    /// Application-wide style: transparent background on translucent windows.
    #[allow(clippy::unused_self)]
    pub fn style(&self, theme: &Theme) -> iced::theme::Style {
        iced::theme::Style {
            background_color: window_background(theme, translucent()),
            text_color: tokens(theme).label,
        }
    }

    /// Handles a message.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AppearanceChanged(mode) => {
                self.appearance = mode;
                Task::none()
            }
            Message::SectionSelected(section) => {
                self.section = section;
                Task::none()
            }
            Message::LibraryViewSelected(view) => {
                self.library_view = view;
                Task::none()
            }
            Message::SearchChanged(query) => {
                self.search = query;
                Task::none()
            }
            Message::FocusSearch => iced::widget::operation::focus(SEARCH_ID),
            Message::WindowFocusChanged(focused) => {
                self.window_focused = focused;
                Task::none()
            }
            Message::DragWindow => window::latest().and_then(window::drag),
            Message::ToggleMaximize => window::latest().and_then(window::toggle_maximize),
            Message::TrafficLight(light) => window::latest().and_then(move |id| match light {
                TrafficLight::Close => window::close(id),
                TrafficLight::Minimize => window::minimize(id, true),
                TrafficLight::Zoom => window::toggle_maximize(id),
            }),
            Message::Resize(direction) => {
                window::latest().and_then(move |id| window::drag_resize(id, direction))
            }
        }
    }

    /// Subscriptions: system appearance, window focus and keyboard shortcuts.
    #[allow(clippy::unused_self)]
    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            system::theme_changes().map(Message::AppearanceChanged),
            window::events().filter_map(|(_id, event)| match event {
                window::Event::Focused => Some(Message::WindowFocusChanged(true)),
                window::Event::Unfocused => Some(Message::WindowFocusChanged(false)),
                _ => None,
            }),
            keyboard::listen().filter_map(shortcut),
        ])
    }

    /// Renders the main window.
    pub fn view(&self) -> Element<'_, Message> {
        let body = row![self.sidebar(), separator(true), self.content()];

        if has_native_traffic_lights() {
            body.into()
        } else {
            resize_frame(body, Message::Resize)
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
                .align_y(iced::Alignment::Center)
                .into()
        };

        let mut items: Column<'_, Message> = column![
            draggable(title_bar),
            container(search_field(
                SEARCH_ID,
                "Search",
                &self.search,
                Message::SearchChanged
            ))
            .padding([0, 2]),
            iced::widget::space().height(10),
            self.sidebar_entry(Section::Home),
            sidebar_section("Library"),
        ]
        .spacing(2)
        .padding([0, 10]);

        for section in Section::LIBRARY {
            items = items.push(self.sidebar_entry(section));
        }

        sidebar(items, translucent())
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
        let trailing: Element<'_, Message> = if self.section.is_library() {
            row![
                segmented(
                    &[
                        (LibraryView::Grid, Icon::Grid),
                        (LibraryView::List, Icon::List)
                    ],
                    self.library_view,
                    Message::LibraryViewSelected,
                ),
                // Sorting arrives with the library in 0.2.0.
                toolbar_button(Icon::Sort, None),
            ]
            .spacing(10)
            .align_y(iced::Alignment::Center)
            .into()
        } else {
            space().into()
        };

        let copy = self.section.empty();

        container(column![
            draggable(toolbar(self.section.title(), trailing)),
            empty_state(copy.icon, copy.title, copy.message, None),
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(tokens(theme).content)),
            ..container::Style::default()
        })
        .into()
    }
}

/// Makes an area of the title bar drag the window; double-click zooms it.
fn draggable<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    mouse_area(content)
        .on_press(Message::DragWindow)
        .on_double_click(Message::ToggleMaximize)
        .into()
}

/// Maps global keyboard shortcuts (⌘ on macOS, Ctrl elsewhere) to messages.
fn shortcut(event: keyboard::Event) -> Option<Message> {
    let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    if !modifiers.command() {
        return None;
    }

    match key.as_ref() {
        keyboard::Key::Character("f") => Some(Message::FocusSearch),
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
        assert!(shortcut(press("9", command())).is_none());
    }

    #[test]
    fn plain_keys_are_not_shortcuts() {
        assert!(shortcut(press("f", Modifiers::empty())).is_none());
    }

    #[test]
    fn selecting_a_section_updates_title() {
        let (mut app, _) = Folio::new();
        let _ = app.update(Message::SectionSelected(Section::Pdfs));
        assert_eq!(app.title(), "Folio — PDFs");
    }
}
