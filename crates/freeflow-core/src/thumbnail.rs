use std::io::Cursor;
use std::path::Path;

use image::ImageReader;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

/// Generates a compact (max 320x320) JPEG thumbnail in memory for image items.
/// The returned bytes are encrypted inside `ItemMetadata` before leaving the device.
pub fn generate_image_thumbnail(path: &Path) -> Option<Vec<u8>> {
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let decoded = reader.decode().ok()?;
    let thumb = if decoded.width() > 320 || decoded.height() > 320 {
        decoded.resize(320, 320, FilterType::Triangle)
    } else {
        decoded
    };
    let rgb = thumb.to_rgb8();
    let mut out = Cursor::new(Vec::new());
    let mut encoder = JpegEncoder::new_with_quality(&mut out, 75);
    encoder.encode_image(&rgb).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb};
    use tempfile::tempdir;

    #[test]
    fn generates_valid_bounded_jpeg_thumbnail_from_png() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sample.png");
        let img = ImageBuffer::from_fn(800, 400, |x, y| {
            Rgb([(x % 255) as u8, (y % 255) as u8, 128])
        });
        img.save(&path).unwrap();

        let thumb = generate_image_thumbnail(&path).expect("thumbnail bytes");
        assert!(thumb.starts_with(&[0xFF, 0xD8]));

        let decoded = image::load_from_memory(&thumb).unwrap();
        assert!(decoded.width() <= 320);
        assert!(decoded.height() <= 320);
    }
}
