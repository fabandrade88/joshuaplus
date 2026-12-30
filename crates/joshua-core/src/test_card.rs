//! Pictures for a film that does not exist, for the phone app in a window on
//! a computer: a pattern that shows what a crop keeps and how far the film
//! is, with blocks where a phone writes the texts.

use image::{Rgb, RgbImage};

use crate::error::Result;
use crate::metadata::rgb_data_url;
use crate::video_edit::{Area, Look, Overlay};

const SQUARES: f64 = 90.0;
const WHITE: [f64; 3] = [255.0; 3];

/// The picture of a film of `width` × `height` when the part `done` (0 to 1)
/// of it is over, as a `data:` address with `side` pixels at most.
///
/// # Errors
/// A picture that cannot be encoded.
pub fn test_card((width, height): (u32, u32), done: f64, look: Option<&Look>, side: u32) -> Result<String> {
    let film = (f64::from(width), f64::from(height));
    let (crop, w, h) = look.map_or((Area { x: 0.0, y: 0.0, width: film.0, height: film.1 }, width, height), |l| {
        (l.crop, l.width, l.height)
    });
    let scale = (f64::from(side) / f64::from(w.max(h))).min(1.0);
    let size = |pixels: u32| ((f64::from(pixels) * scale) as u32).max(1);
    let overlay = look.and_then(|l| l.overlay.as_ref());
    let picture = RgbImage::from_fn(size(w), size(h), |x, y| {
        let (x, y) = (f64::from(x) / scale, f64::from(y) / scale);
        let filmed = pattern(
            crop.x + x * crop.width / f64::from(w),
            crop.y + y * crop.height / f64::from(h),
            film,
            done.clamp(0.0, 1.0),
        );
        let colour = overlay.map_or(filmed, |o| written(o, filmed, x, y, f64::from(h)));
        Rgb(colour.map(|c| c.clamp(0.0, 255.0) as u8))
    });
    rgb_data_url(&picture)
}

/// Squares that change their colour across the film, and a line that goes
/// from left to right as it passes.
fn pattern(x: f64, y: f64, (width, height): (f64, f64), done: f64) -> [f64; 3] {
    if (x - done * width).abs() < 4.0 {
        return WHITE;
    }
    let light = if ((x / SQUARES) as i64 + (y / SQUARES) as i64) % 2 == 0 { 1.0 } else { 0.8 };
    [60.0 + 120.0 * x / width, 70.0 + 60.0 * y / height, 170.0 - 90.0 * x / width].map(|c| c * light)
}

fn written(overlay: &Overlay, below: [f64; 3], x: f64, y: f64, height: f64) -> [f64; 3] {
    let mut colour = below.map(|c| c * (1.0 - shade(overlay, y / height)));
    let inside = |a: &Area| (a.x..a.x + a.width).contains(&x) && (a.y..a.y + a.height).contains(&y);
    if overlay.cover.as_ref().is_some_and(|c| inside(&c.area)) {
        colour = [90.0, 60.0, 130.0];
    }
    if overlay.bar.as_ref().is_some_and(inside) {
        colour = [255.0, 176.0, 0.0];
    }
    for line in &overlay.lines {
        let long = (line.text.chars().count() as f64 * line.size * 0.5).min(line.width);
        let block = Area { x: line.x, y: line.baseline - line.size * 0.7, width: long, height: line.size * 0.7 };
        if inside(&block) {
            colour = colour.map(|c| c + (255.0 - c) * line.alpha);
        }
    }
    colour
}

/// How dark it is at `at`, between the two points around it.
fn shade(overlay: &Overlay, at: f64) -> f64 {
    let Some(next) = overlay.shade.iter().position(|s| s.at >= at) else {
        return overlay.shade.last().map_or(0.0, |s| s.alpha);
    };
    let (to, from) = (overlay.shade[next], overlay.shade[next.saturating_sub(1)]);
    let part = if to.at > from.at { (at - from.at) / (to.at - from.at) } else { 1.0 };
    from.alpha + (to.alpha - from.alpha) * part
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;

    use super::*;
    use crate::video_edit::{SongTexts, VideoChoices, VideoEdit, VideoFormat, look};

    fn picture(done: f64, look: Option<&Look>, side: u32) -> RgbImage {
        let url = test_card((1920, 1080), done, look, side).unwrap();
        let jpeg = url.strip_prefix("data:image/jpeg;base64,").unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(jpeg).unwrap();
        image::load_from_memory(&bytes).unwrap().to_rgb8()
    }

    #[test]
    fn the_card_has_the_shape_of_the_video_and_shows_the_time() {
        let film = picture(0.5, None, 960);
        assert_eq!(film.dimensions(), (960, 540));
        assert!(film.get_pixel(480, 100).0.iter().all(|c| *c > 200), "half of the film is over");

        let choices = VideoChoices { format: VideoFormat::Vertical, title: true, ..Default::default() };
        let song = SongTexts { title: "Asa Branca".into(), ..Default::default() };
        let look = look(1920, 1080, &VideoEdit { choices, focus: 0.5, cut: None }, &song).unwrap();
        let video = picture(0.0, Some(&look), 960);
        assert_eq!(video.dimensions(), (540, 960));
        let title = &look.overlay.as_ref().unwrap().lines[0];
        let (x, y) = ((title.x + 20.0) / 2.0, (title.baseline - title.size * 0.35) / 2.0);
        assert!(video.get_pixel(x as u32, y as u32).0.iter().all(|c| *c > 200), "the title is there");
    }
}
