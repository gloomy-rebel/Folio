//! Cover thumbnails.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

use crate::Error;

/// Thumbnail width in pixels (twice the grid cover width, for high-density screens).
pub const THUMBNAIL_WIDTH: u32 = 280;
/// Thumbnail height in pixels.
pub const THUMBNAIL_HEIGHT: u32 = 420;

/// Decodes a cover image and returns a JPEG thumbnail that fits within
/// [`THUMBNAIL_WIDTH`] × [`THUMBNAIL_HEIGHT`], keeping its aspect ratio.
pub fn thumbnail(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let image = image::load_from_memory(bytes)?;
    let image = if image.width() > THUMBNAIL_WIDTH || image.height() > THUMBNAIL_HEIGHT {
        image.resize(THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT, FilterType::Lanczos3)
    } else {
        image
    };

    let mut out = Cursor::new(Vec::new());
    JpegEncoder::new_with_quality(&mut out, 88).encode_image(&image.to_rgb8())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(width, height, image::Rgb([200, 40, 90]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn large_covers_are_downscaled_preserving_aspect() {
        let thumb = image::load_from_memory(&thumbnail(&png(1400, 2100)).unwrap()).unwrap();
        assert_eq!(
            (thumb.width(), thumb.height()),
            (THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT)
        );
    }

    #[test]
    fn small_covers_keep_their_size() {
        let thumb = image::load_from_memory(&thumbnail(&png(100, 150)).unwrap()).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (100, 150));
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(thumbnail(b"not an image").is_err());
    }
}
