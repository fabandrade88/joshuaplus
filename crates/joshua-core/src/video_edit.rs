//! How a film becomes a video to share: the shape of its picture, the texts
//! on it, and the part of the song it shows.
//!
//! Only decides where everything goes, in pixels from the top left. Drawing
//! is the system's work ([`Look`] is all it needs to know), so that every
//! phone gives the same video.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::security::is_dangerous_char;

/// Longest line of the user's own, in characters.
pub const MAX_LINE_CHARS: usize = 80;
/// Shortest video that a cut may leave: Instagram and TikTok refuse less.
pub const MIN_VIDEO_SECS: f64 = 3.0;

// What Reels, Shorts and TikTok draw their own buttons and texts on, as parts
// of an upright picture: the most any of them takes. The lower third belongs
// to them, so the texts go to the top.
const COVERED_TOP: f64 = 0.15;
const COVERED_LEFT: f64 = 0.06;
const COVERED_RIGHT: f64 = 0.18;
/// Pictures that much higher than wide fill the screen of those apps.
const FULL_SCREEN: f64 = 1.6;

/// The shape of the picture. The sizes are those of the desktop's studio
/// (`app/src/lib/video/formats.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VideoFormat {
    /// As the phone was held.
    #[default]
    Filmed,
    Youtube,
    Vertical,
    Square,
    Portrait,
}

impl VideoFormat {
    fn size(self) -> Option<(u32, u32)> {
        match self {
            Self::Filmed => None,
            Self::Youtube => Some((1920, 1080)),
            Self::Vertical => Some((1080, 1920)),
            Self::Square => Some((1080, 1080)),
            Self::Portrait => Some((1080, 1350)),
        }
    }

    /// For the name of the file.
    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            Self::Filmed => "",
            Self::Youtube => "youtube",
            Self::Vertical => "vertical",
            Self::Square => "square",
            Self::Portrait => "portrait",
        }
    }
}

/// What the user finds again at the next video.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct VideoChoices {
    pub format: VideoFormat,
    pub cover: bool,
    pub title: bool,
    pub artist: bool,
    /// A line of the user's own; empty for none.
    pub line: String,
}

impl VideoChoices {
    /// With a line that can be drawn: one line, not too long, and without
    /// characters that turn the text around them. Those that join emoji stay.
    #[must_use]
    pub fn cleaned(mut self) -> Self {
        let joins = |c: char| matches!(c, '\u{200C}' | '\u{200D}');
        let shown: String = self
            .line
            .chars()
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .filter(|c| joins(*c) || !is_dangerous_char(*c))
            .collect();
        let line = shown.split_whitespace().collect::<Vec<_>>().join(" ");
        self.line = line.chars().take(MAX_LINE_CHARS).collect::<String>().trim_end().to_owned();
        self
    }
}

/// A part of the song, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub from: f64,
    pub to: f64,
}

impl Part {
    /// What `cut` leaves of this part. `None` if that is not a video.
    #[must_use]
    pub fn cut(self, cut: Option<Self>) -> Option<Self> {
        let Some(cut) = cut else { return Some(self) };
        if !cut.from.is_finite() || !cut.to.is_finite() {
            return None;
        }
        let left = Self { from: cut.from.max(self.from), to: cut.to.min(self.to) };
        let shortest = MIN_VIDEO_SECS.min(self.to - self.from);
        // A millisecond for the way through the interface.
        (left.to - left.from >= shortest - 1e-3).then_some(left)
    }
}

/// What the user wants to be made of a film.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VideoEdit {
    pub choices: VideoChoices,
    /// Which part stays of a picture that is too wide or too high for the
    /// format: 0 is its left or top end, 1 the other one.
    pub focus: f64,
    /// The part of the song that is shown; `None` for all that was filmed.
    pub cut: Option<Part>,
}

/// What can be written on a video.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SongTexts {
    pub cover: Option<PathBuf>,
    pub title: String,
    pub artist: String,
}

/// How the pictures of a film are drawn.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    /// The part of the film's picture that fills the video.
    pub crop: Area,
    pub width: u32,
    pub height: u32,
    /// Bits a second for the encoder.
    pub bit_rate: u32,
    pub overlay: Option<Overlay>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Overlay {
    /// Black behind the texts, from the top of the picture to its bottom.
    pub shade: Vec<Shade>,
    pub cover: Option<Cover>,
    /// The coloured bar above the texts.
    pub bar: Option<Area>,
    pub lines: Vec<Line>,
}

/// How dark the shade is at `at` (0 is the top of the picture, 1 its bottom).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Shade {
    pub at: f64,
    pub alpha: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cover {
    pub path: PathBuf,
    pub area: Area,
    pub radius: f64,
}

/// A line of white text. What does not fit `width` is drawn smaller, down to
/// three quarters, and then cut with an ellipsis.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub text: String,
    pub x: f64,
    pub baseline: f64,
    pub width: f64,
    pub size: f64,
    pub bold: bool,
    pub alpha: f64,
}

/// How to draw a film of `width` × `height`, or `None` if its pictures stay
/// as they are and can be copied.
#[must_use]
pub fn look(width: u32, height: u32, edit: &VideoEdit, song: &SongTexts) -> Option<Look> {
    // Encoders only take even sizes.
    let (w, h) = edit.choices.format.size().unwrap_or((width & !1, height & !1));
    let overlay = overlay(f64::from(w), f64::from(h), &edit.choices, song);
    if (w, h) == (width, height) && overlay.is_none() {
        return None;
    }
    let crop = crop(f64::from(width), f64::from(height), f64::from(w) / f64::from(h), edit.focus);
    Some(Look { crop, width: w, height: h, bit_rate: bit_rate(w, h), overlay })
}

/// The largest part with the shape `ratio` (width by height).
fn crop(width: f64, height: f64, ratio: f64, focus: f64) -> Area {
    let focus = if focus.is_finite() { focus.clamp(0.0, 1.0) } else { 0.5 };
    if width / height > ratio {
        let kept = height * ratio;
        Area { x: (width - kept) * focus, y: 0.0, width: kept, height }
    } else {
        let kept = width / ratio;
        Area { x: 0.0, y: (height - kept) * focus, width, height: kept }
    }
}

/// The apps encode every video again, so they get more than they will show;
/// about 90 MB a minute at 1080p.
fn bit_rate(width: u32, height: u32) -> u32 {
    width.saturating_mul(height).saturating_mul(6).clamp(8_000_000, 16_000_000)
}

/// Cover, song and artist as the desktop's studio draws them
/// (`drawTitle` in `studio.svelte.ts`), and a line of the user's own.
fn overlay(w: f64, h: f64, choices: &VideoChoices, song: &SongTexts) -> Option<Overlay> {
    let full_screen = h > w * FULL_SCREEN;
    let upright = h > w * 1.2;
    // Larger where a phone shows the picture small: a full screen is as wide
    // as the phone, and its smallest text should still be read.
    let larger = if full_screen {
        1.4
    } else if upright {
        1.1
    } else {
        1.0
    };
    let unit = w.min(h) / 1080.0 * larger;
    let pad = 40.0 * unit;
    let texts = texts(choices, song);
    let cover = song.cover.as_ref().filter(|_| choices.cover);
    if texts.is_empty() && cover.is_none() {
        return None;
    }

    // From the bar to a little below the last line.
    let rise = unit * if texts.first().is_some_and(|t| t.bold) { 44.0 } else { 34.0 };
    let below = 6.0 * unit;
    let between = 30.0 * unit;
    let first_to_last = between * texts.len().saturating_sub(1) as f64;
    let text_height = if texts.is_empty() { 0.0 } else { rise + first_to_last + below };
    let side = text_height.max(92.0 * unit);
    let height = if cover.is_some() { side } else { text_height };

    let (left, right) = if full_screen { (w * COVERED_LEFT, w * (1.0 - COVERED_RIGHT)) } else { (pad, w - pad) };
    let bottom = if full_screen { h * COVERED_TOP + height } else { h - pad + below };
    let text_x = if cover.is_some() { left + side + 18.0 * unit } else { left };
    let first = bottom - below - first_to_last;
    let line = |(i, t): (usize, Text)| Line {
        text: t.text.to_owned(),
        x: text_x,
        baseline: first + between * i as f64,
        width: right - text_x,
        size: unit * if t.bold { 32.0 } else { 22.0 },
        bold: t.bold,
        alpha: if t.bold { 1.0 } else { 0.75 },
    };
    Some(Overlay {
        shade: shade(h, bottom, full_screen, upright),
        bar: (!texts.is_empty()).then_some(Area { x: text_x, y: first - rise, width: 40.0 * unit, height: 4.0 * unit }),
        cover: cover.map(|path| Cover {
            path: path.clone(),
            area: Area { x: left, y: bottom - side, width: side, height: side },
            radius: 8.0 * unit,
        }),
        lines: texts.into_iter().enumerate().map(line).collect(),
    })
}

#[derive(Debug, Clone, Copy)]
struct Text<'a> {
    text: &'a str,
    bold: bool,
}

/// The user's own line takes the place of the title if there is none.
fn texts<'a>(choices: &'a VideoChoices, song: &'a SongTexts) -> Vec<Text<'a>> {
    let title = if choices.title { song.title.trim() } else { "" };
    let artist = if choices.artist { song.artist.trim() } else { "" };
    let own = choices.line.trim();
    let ordered = if title.is_empty() {
        [(own, true), (artist, false), ("", false)]
    } else {
        [(title, true), (artist, false), (own, false)]
    };
    ordered.into_iter().filter(|(text, _)| !text.is_empty()).map(|(text, bold)| Text { text, bold }).collect()
}

fn shade(height: f64, bottom: f64, full_screen: bool, upright: bool) -> Vec<Shade> {
    let at = |at, alpha| Shade { at, alpha };
    if full_screen {
        let end = bottom / height;
        vec![at(0.0, 0.45), at(end, 0.4), at(end + 0.08, 0.0)]
    } else {
        vec![at(if upright { 0.84 } else { 0.76 }, 0.0), at(1.0, 0.55)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANDSCAPE: (u32, u32) = (1920, 1080);
    const UPRIGHT: (u32, u32) = (1080, 1920);

    fn song() -> SongTexts {
        SongTexts { cover: Some("cover.jpg".into()), title: "Asa Branca".into(), artist: "Luiz Gonzaga".into() }
    }

    fn edit(format: VideoFormat, texts: bool, line: &str) -> VideoEdit {
        let choices = VideoChoices { format, cover: texts, title: texts, artist: texts, line: line.into() };
        VideoEdit { choices, focus: 0.5, cut: None }
    }

    fn drawn((w, h): (u32, u32), edit: &VideoEdit) -> Look {
        look(w, h, edit, &song()).unwrap()
    }

    #[test]
    fn a_film_that_stays_as_it_is_is_copied() {
        for (w, h) in [LANDSCAPE, UPRIGHT] {
            assert_eq!(look(w, h, &edit(VideoFormat::Filmed, false, ""), &song()), None);
        }
        assert_eq!(look(1080, 1920, &edit(VideoFormat::Vertical, false, ""), &song()), None, "it has that shape");
        assert_eq!(look(1920, 1080, &edit(VideoFormat::Youtube, false, "  "), &song()), None);
        // Nothing to write is nothing to draw.
        assert_eq!(look(1920, 1080, &edit(VideoFormat::Filmed, true, ""), &SongTexts::default()), None);
        assert!(look(1080, 1920, &edit(VideoFormat::Youtube, false, ""), &song()).is_some());
    }

    #[test]
    fn a_format_is_filled_without_bars_with_the_part_the_user_chose() {
        let formats = [VideoFormat::Youtube, VideoFormat::Vertical, VideoFormat::Square, VideoFormat::Portrait];
        for (fw, fh) in [LANDSCAPE, UPRIGHT, (1440, 1080), (640, 640)] {
            for format in formats {
                for focus in [0.0, 0.3, 1.0] {
                    let Some(look) = look(fw, fh, &VideoEdit { focus, ..edit(format, false, "") }, &song()) else {
                        continue;
                    };
                    let c = look.crop;
                    let shape = f64::from(look.width) / f64::from(look.height);
                    assert!((c.width / c.height - shape).abs() < 1e-9, "not squeezed: {look:?}");
                    assert!(c.x >= 0.0 && c.y >= 0.0, "{c:?}");
                    assert!(c.x + c.width <= f64::from(fw) + 1e-9 && c.y + c.height <= f64::from(fh) + 1e-9, "{c:?}");
                    assert!(
                        c.width > f64::from(fw) - 1e-9 || c.height > f64::from(fh) - 1e-9,
                        "as much as fits: {c:?}"
                    );
                }
            }
        }
        let kept = |focus| drawn(LANDSCAPE, &VideoEdit { focus, ..edit(VideoFormat::Vertical, false, "") }).crop.x;
        assert_eq!([kept(0.0), kept(0.5), kept(1.0)], [0.0, 656.25, 1312.5]);
        assert_eq!([kept(-3.0), kept(f64::NAN), kept(1e300)], [0.0, 656.25, 1312.5]);
        assert_eq!(drawn((1921, 1081), &edit(VideoFormat::Filmed, false, "")).width, 1920, "encoders need even sizes");
    }

    #[test]
    fn texts_stay_clear_of_the_buttons_of_other_apps() {
        for line in ["", "Bateria: eu mesmo 🥁"] {
            for (format, texts) in
                [(VideoFormat::Vertical, true), (VideoFormat::Vertical, false), (VideoFormat::Filmed, true)]
            {
                if !texts && line.is_empty() {
                    continue;
                }
                let overlay = drawn(UPRIGHT, &edit(format, texts, line)).overlay.unwrap();
                let boxes =
                    overlay.lines.iter().map(|l| (l.x, l.baseline - l.size, l.x + l.width, l.baseline + l.size * 0.4));
                let cover = overlay.cover.iter().map(|c| c.area).chain(overlay.bar);
                for (x0, y0, x1, y1) in boxes.chain(cover.map(|a| (a.x, a.y, a.x + a.width, a.y + a.height))) {
                    assert!(x0 >= 64.0 && x1 <= 886.0, "{x0}..{x1}");
                    assert!(y0 >= 287.9 && y1 <= 1248.0, "{y0}..{y1}");
                }
            }
        }
    }

    #[test]
    fn everything_lies_inside_the_picture_and_below_each_other() {
        for (w, h) in [LANDSCAPE, UPRIGHT, (1440, 1080), (320, 240)] {
            for format in [VideoFormat::Filmed, VideoFormat::Youtube, VideoFormat::Square, VideoFormat::Portrait] {
                let look = drawn((w, h), &edit(format, true, "Rec by Zé"));
                let overlay = look.overlay.unwrap();
                let (width, height) = (f64::from(look.width), f64::from(look.height));
                let texts: Vec<_> = overlay.lines.iter().map(|l| l.text.as_str()).collect();
                assert_eq!(texts, ["Asa Branca", "Luiz Gonzaga", "Rec by Zé"]);
                let (bar, cover) = (overlay.bar.unwrap(), overlay.cover.unwrap().area);
                assert!(bar.y + bar.height < overlay.lines[0].baseline - overlay.lines[0].size * 0.8);
                assert!(cover.y <= bar.y + 1e-9 && cover.x + cover.width < bar.x, "beside the texts");
                assert!(overlay.lines.windows(2).all(|l| l[1].baseline - l[0].baseline >= l[1].size));
                assert!(overlay.lines.iter().all(|l| l.x + l.width <= width && l.baseline + l.size * 0.4 < height));
                assert!(overlay.shade.iter().all(|s| (0.0..=1.0).contains(&s.at) && (0.0..=1.0).contains(&s.alpha)));
            }
        }
    }

    #[test]
    fn the_users_line_can_stand_alone() {
        let line = |title, own: &str| {
            let mut edit = edit(VideoFormat::Square, false, own);
            (edit.choices.title, edit.choices.artist) = (title, true);
            drawn(LANDSCAPE, &edit).overlay.unwrap().lines.into_iter().map(|l| (l.text, l.bold)).collect::<Vec<_>>()
        };
        assert_eq!(line(false, "Drum cover"), [("Drum cover".into(), true), ("Luiz Gonzaga".into(), false)]);
        assert_eq!(line(true, "Drum cover")[2], ("Drum cover".into(), false));
        assert_eq!(line(false, ""), [("Luiz Gonzaga".into(), false)]);
    }

    #[test]
    fn a_line_is_one_line_and_keeps_its_emoji() {
        let cleaned = |line: &str| VideoChoices { line: line.into(), ..Default::default() }.cleaned().line;
        assert_eq!(cleaned("  Só\n a\tbateria\u{0} "), "Só a bateria");
        assert_eq!(cleaned("👩🏽‍🎤 & 🏴‍☠️"), "👩🏽‍🎤 & 🏴‍☠️");
        assert_eq!(cleaned("שלום עולם"), "שלום עולם");
        assert_eq!(cleaned("a\u{202E}b\u{2067}c"), "abc", "nothing turns the rest of the line around");
        assert_eq!(cleaned(&"x".repeat(5_000)).len(), MAX_LINE_CHARS);
    }

    #[test]
    fn a_cut_stays_inside_the_film_and_leaves_a_video() {
        let film = Part { from: 10.0, to: 100.0 };
        let cut = |from, to| film.cut(Some(Part { from, to }));
        assert_eq!(film.cut(None), Some(film));
        assert_eq!(cut(20.0, 30.0), Some(Part { from: 20.0, to: 30.0 }));
        assert_eq!(cut(-5.0, 1e12), Some(film));
        assert_eq!(cut(20.0, 23.0 - 1e-6), Some(Part { from: 20.0, to: 23.0 - 1e-6 }));
        for (from, to) in [(30.0, 20.0), (20.0, 22.0), (200.0, 300.0), (f64::NAN, 30.0), (20.0, f64::INFINITY)] {
            assert_eq!(cut(from, to), None, "{from}..{to}");
        }
        let short = Part { from: 0.0, to: 1.5 };
        assert_eq!(short.cut(Some(short)), Some(short), "a film shorter than that can still be shared");
        assert_eq!(short.cut(Some(Part { from: 0.0, to: 1.0 })), None);
    }
}
