/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:23.735882
+ Revised: 	2026/12/25 20:36:58.765416
*/

//! What an uploaded picture is made into: upright, cut as its owner chose, no larger than needed,
//! and a JPEG.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};

/// The most each kind of picture is kept at: `(width, height)`.
pub type Fit = (u32, u32);

/// The picture of an account.
pub const AVATAR: Fit = (256, 256);
/// The banner of an account.
pub const BACKGROUND: Fit = (1280, 480);
/// A poster.
pub const POSTER: Fit = (800, 1200);
/// A backdrop, or the still of an episode.
pub const BACKDROP: Fit = (1280, 720);

/// What phones, browsers and the catalogues make. No other decoder is run on a stranger's file.
const FORMATS: [ImageFormat; 4] = [
    ImageFormat::Jpeg,
    ImageFormat::Png,
    ImageFormat::WebP,
    ImageFormat::Gif,
];
/// A tiny file can declare a huge canvas, and decoding makes room for it.
const MOST_PIXELS: u64 = 50_000_000;
/// What those take at 4 bytes each. A picture with finer colours takes 8.
const MOST_BYTES: u64 = 4 * MOST_PIXELS;
/// Past this the Python server's library doesn't even look at the picture.
const ABSURD_PIXELS: u64 = 178_956_970;
const QUALITY: u8 = 85;

/// Why a file isn't used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PictureError {
    /// It has more pixels than any photo.
    #[error("That image is too large")]
    TooLarge,
    /// It isn't a picture, or it is broken.
    #[error("Could not read that image file")]
    Unreadable,
}

/// The part of a picture to keep, in fractions of its upright width and height.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Crop {
    /// Where it begins, from the left.
    pub x: f64,
    /// Where it begins, from the top.
    pub y: f64,
    /// How wide it is.
    pub w: f64,
    /// How high it is.
    pub h: f64,
}

fn unreadable(error: &image::ImageError) -> PictureError {
    tracing::debug!("a picture can't be read: {error}");
    PictureError::Unreadable
}

/// The picture turned the way its EXIF data says: the JPEG made from it carries none.
fn upright(raw: &[u8]) -> Result<DynamicImage, PictureError> {
    let reader = ImageReader::new(Cursor::new(raw))
        .with_guessed_format()
        .map_err(|_| PictureError::Unreadable)?;
    if !reader
        .format()
        .is_some_and(|format| FORMATS.contains(&format))
    {
        return Err(PictureError::Unreadable);
    }
    let mut decoder = reader.into_decoder().map_err(|error| unreadable(&error))?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if pixels > ABSURD_PIXELS {
        return Err(PictureError::Unreadable);
    }
    if pixels > MOST_PIXELS || decoder.total_bytes() > MOST_BYTES {
        return Err(PictureError::TooLarge);
    }
    let turned = decoder.orientation().map_err(|error| unreadable(&error))?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|error| unreadable(&error))?;
    picture.apply_orientation(turned);
    Ok(picture)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a fraction of a picture's side, or a hair past it, is a small positive number"
)]
fn side(fraction: f64, whole: u32) -> u32 {
    (fraction * f64::from(whole)).round_ties_even() as u32
}

fn cropped(picture: &DynamicImage, crop: Crop) -> DynamicImage {
    let (width, height) = (picture.width(), picture.height());
    let (left, top) = (side(crop.x, width), side(crop.y, height));
    let (right, bottom) = (side(crop.x + crop.w, width), side(crop.y + crop.h, height));
    picture.crop_imm(left, top, right - left, bottom - top)
}

/// The whole number beside `exact` that keeps the shape best.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is between 0 and the side of a picture"
)]
fn nearest(exact: f64, off: impl Fn(f64) -> f64) -> u32 {
    let (below, above) = (exact.floor(), exact.ceil());
    let best = if off(above) < off(below) {
        above
    } else {
        below
    };
    best.max(1.0) as u32
}

/// The size a picture is scaled down to, its shape kept.
fn fitted((width, height): Fit, (most_wide, most_high): Fit) -> Fit {
    if width <= most_wide && height <= most_high {
        return (width, height);
    }
    let shape = f64::from(width) / f64::from(height);
    let (wide, high) = (f64::from(most_wide), f64::from(most_high));
    if wide / high >= shape {
        let wide = nearest(high * shape, |wide| (shape - wide / high).abs());
        (wide, most_high)
    } else {
        let off = |high: f64| {
            if high == 0.0 {
                0.0
            } else {
                (shape - wide / high).abs()
            }
        };
        (most_wide, nearest(wide / shape, off))
    }
}

/// The JPEG that is kept of an uploaded picture. It takes long: call it off the async threads.
///
/// # Errors
///
/// When the bytes aren't a picture, or one that is too large.
pub fn normal_jpeg(raw: &[u8], fit: Fit, crop: Option<Crop>) -> Result<Vec<u8>, PictureError> {
    let mut picture = upright(raw)?;
    if let Some(crop) = crop {
        picture = cropped(&picture, crop);
    }
    let size = (picture.width(), picture.height());
    if size.0 == 0 || size.1 == 0 {
        return Err(PictureError::Unreadable);
    }
    let (width, height) = fitted(size, fit);
    if (width, height) != size {
        picture = picture.resize_exact(width, height, FilterType::CatmullRom);
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
        .encode_image(&picture.to_rgb8())
        .map_err(|error| unreadable(&error))?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(width, height)
            .write_to(&mut file, ImageFormat::Png)
            .expect("a picture");
        file.into_inner()
    }

    fn size(jpeg: &[u8]) -> Fit {
        let picture = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg).expect("a JPEG");
        (picture.width(), picture.height())
    }

    /// The sizes are Pillow's.
    #[test]
    fn a_large_picture_is_scaled_down_and_keeps_its_shape() {
        let made =
            |width, height| size(&normal_jpeg(&png(width, height), AVATAR, None).expect("one"));
        assert_eq!(made(96, 40), (96, 40));
        assert_eq!(made(600, 401), (256, 171));
        assert_eq!(made(3, 1000), (1, 256));
        assert_eq!(made(1000, 1), (256, 1));
    }

    #[test]
    fn the_part_its_owner_chose_is_kept() {
        let crop = |w, h| Crop {
            x: 0.1,
            y: 0.1,
            w,
            h,
        };
        let made = |crop| normal_jpeg(&png(96, 96), AVATAR, Some(crop));
        assert_eq!(made(crop(0.5, 0.25)).map(|jpeg| size(&jpeg)), Ok((48, 24)));
        assert_eq!(made(crop(0.0001, 0.5)), Err(PictureError::Unreadable));
    }

    #[test]
    fn what_isnt_a_usable_picture_is_refused() {
        assert_eq!(
            normal_jpeg(b"text", AVATAR, None),
            Err(PictureError::Unreadable)
        );
        assert_eq!(
            normal_jpeg(&png(9, 9)[..60], AVATAR, None),
            Err(PictureError::Unreadable)
        );
        let huge = png(10_000, 5_001);
        assert_eq!(
            normal_jpeg(&huge, AVATAR, None),
            Err(PictureError::TooLarge)
        );
    }

    #[test]
    fn fine_colours_count_for_the_memory_they_take() {
        let mut file = Cursor::new(Vec::new());
        DynamicImage::new_rgba16(5_000, 5_001)
            .write_to(&mut file, ImageFormat::Png)
            .expect("a picture");
        let made = normal_jpeg(&file.into_inner(), AVATAR, None);
        assert_eq!(made, Err(PictureError::TooLarge));
    }
}
