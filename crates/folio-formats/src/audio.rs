//! Audiobook metadata from embedded tags (M4B/M4A, MP3, FLAC, Ogg, Opus).

use std::path::Path;

use lofty::prelude::*;

use crate::{Error, Metadata};

/// Reads title, author and cover art from an audio file's tags.
///
/// For audiobooks the album is usually the book title, so it is preferred over
/// the track title; the album artist is preferred over the track artist.
pub fn read_metadata(path: &Path) -> Result<Metadata, Error> {
    let tagged = lofty::read_from_path(path).map_err(|e| Error::Audio(e.to_string()))?;
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return Ok(Metadata::default());
    };

    let clean = |s: Option<std::borrow::Cow<'_, str>>| {
        s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
    };

    let title = clean(tag.album()).or_else(|| clean(tag.title()));
    let author =
        clean(tag.get_string(ItemKey::AlbumArtist).map(Into::into)).or_else(|| clean(tag.artist()));

    Ok(Metadata {
        title,
        authors: author.into_iter().collect(),
        cover: tag.pictures().first().map(|p| p.data().to_vec()),
        ..Metadata::default()
    })
}
