/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:57:57.943434
+ Revised: 	2026/12/25 17:57:57.943434
*/

//! QR codes as pictures inside a page.

use std::fmt::Write;

use qrcodegen::{QrCode, QrCodeEcc};
use renar_api_shared::ApiError;

/// The white rim readers need, in dots.
const RIM: i32 = 4;
/// How many pixels a dot is wide.
const SCALE: i32 = 4;

/// The code of a text: dark on white in both of the panel's looks, because readers need that.
pub fn picture(text: &str) -> Result<String, ApiError> {
    let code = QrCode::encode_text(text, QrCodeEcc::Low);
    let code = code.map_err(|error| ApiError::Crash(format!("no QR code: {error}")))?;
    let size = code.size() + 2 * RIM;
    let wide = size * SCALE;
    let mut dots = String::new();
    for y in 0..code.size() {
        for x in (0..code.size()).filter(|x| code.get_module(*x, y)) {
            // Writing to a string can't fail.
            let _ = write!(dots, "M{} {}h1v1h-1z", x + RIM, y + RIM);
        }
    }
    Ok(format!(
        "<svg width=\"{wide}\" height=\"{wide}\" viewBox=\"0 0 {size} {size}\" class=\"segno\">\
         <path fill=\"#fff\" d=\"M0 0h{size}v{size}h-{size}z\"/>\
         <path fill=\"#000\" shape-rendering=\"crispEdges\" d=\"{dots}\"/></svg>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_has_its_three_corners_and_its_rim() {
        let picture = picture("a text").expect("it is short");
        assert!(picture.starts_with("<svg width=\"116\" height=\"116\" viewBox=\"0 0 29 29\""));
        for corner in ["M4 4h1", "M24 4h1", "M4 24h1"] {
            assert!(picture.contains(corner), "{corner}");
        }
        assert!(!picture.contains("M3 ") && !picture.contains("M25 "));
    }

    #[test]
    fn a_text_too_long_for_a_code_is_an_error() {
        assert!(picture(&"x".repeat(5000)).is_err());
    }
}
