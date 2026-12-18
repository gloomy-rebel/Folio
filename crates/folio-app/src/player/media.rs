//! Media keys, headphone buttons and the system's "Now Playing".

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use iced::Subscription;
use iced::futures::channel::mpsc;
pub use souvlaki::{MediaControlEvent, SeekDirection};
use souvlaki::{MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};

/// Where the system's commands go. They arrive on threads of the system.
static COMMANDS: Mutex<Option<mpsc::UnboundedSender<MediaControlEvent>>> = Mutex::new(None);

/// What the system shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    pub title: String,
    pub book: String,
    pub author: String,
    pub cover: Option<String>,
    pub duration: Duration,
    pub position: Duration,
    pub active: bool,
}

/// The connection to the system; nothing happens without one.
#[derive(Debug, Default)]
pub struct Media {
    controls: Option<MediaControls>,
    shown: Option<Playing>,
}

impl Media {
    /// Connects to the system. Windows needs the handle of a window that stays open.
    pub fn connect(&mut self, window: Option<isize>) {
        if cfg!(test) {
            return;
        }
        let config = PlatformConfig {
            display_name: "Folio",
            dbus_name: "io.github.gloomyrebel.folio",
            hwnd: window.map(|handle| handle as *mut std::ffi::c_void),
        };
        self.shown = None;
        self.controls = MediaControls::new(config)
            .and_then(|mut controls| {
                controls.attach(|command| {
                    let commands = COMMANDS.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(commands) = &*commands {
                        let _ = commands.unbounded_send(command);
                    }
                })?;
                Ok(controls)
            })
            .inspect_err(|e| tracing::info!(error = ?e, "no media keys"))
            .ok();
    }

    pub fn is_connected(&self) -> bool {
        self.controls.is_some()
    }

    /// Nothing is loaded any more.
    pub fn disconnect(&mut self) {
        if let Some(mut controls) = self.controls.take() {
            let _ = controls.set_playback(MediaPlayback::Stopped);
        }
        self.shown = None;
    }

    /// Shows what is playing.
    pub fn show(&mut self, now: Playing) {
        let Some(controls) = &mut self.controls else {
            return;
        };
        let same = self.shown.as_ref().is_some_and(|shown| {
            (&shown.title, &shown.book, shown.duration) == (&now.title, &now.book, now.duration)
        });
        let mut result = Ok(());
        if !same {
            result = controls.set_metadata(MediaMetadata {
                title: Some(&now.title),
                album: Some(&now.book),
                artist: Some(&now.author),
                cover_url: now.cover.as_deref(),
                duration: Some(now.duration),
            });
        }
        let progress = Some(MediaPosition(now.position));
        let result = result.and(controls.set_playback(if now.active {
            MediaPlayback::Playing { progress }
        } else {
            MediaPlayback::Paused { progress }
        }));
        if let Err(error) = result {
            tracing::debug!(?error, "the system does not show what is playing");
        }
        self.shown = Some(now);
    }
}

/// Commands from media keys and the system.
pub fn commands() -> Subscription<MediaControlEvent> {
    Subscription::run(|| {
        let (sender, receiver) = mpsc::unbounded();
        *COMMANDS.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
        receiver
    })
}
