//! Folio — a beautiful, private reader for e-books, PDFs and audiobooks.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod clock;
mod fonts;
mod look_up;
mod player;
mod reader;
mod section;
mod selection;
mod speech;
mod view;
mod watch;

use app::Folio;
use tracing_subscriber::EnvFilter;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("folio=info,warn")),
        )
        .init();

    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting Folio");

    iced::daemon(Folio::new, Folio::update, Folio::view)
        .title(Folio::title)
        .theme(Folio::theme)
        .style(Folio::style)
        .subscription(Folio::subscription)
        .default_font(folio_aqua::theme::ui_font())
        .antialiasing(true)
        .run()?;

    Ok(())
}
