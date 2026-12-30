//! Persistent user preferences (`settings.json` in the OS config dir).

use std::io::Read;
use std::path::{Path, PathBuf};

use joshua_core::separation::StemFormat;
use joshua_core::video_edit::VideoChoices;
use serde::{Deserialize, Serialize};

pub const LOCALES: &[&str] = &["en", "pt-BR", "de"];
const MAX_SETTINGS_BYTES: u64 = 64 * 1024;

/// Which separation engine new imports use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SeparatorChoice {
    /// Built-in neural engine (offline, 6 stems). Default.
    #[default]
    #[serde(alias = "auto", alias = "demucs")]
    Studio,
    /// Built-in DSP (instant preview quality, 4 stems).
    #[serde(alias = "spectral")]
    Quick,
    /// External service (LALAL.AI) — requires the user's key and consent.
    Cloud,
}

/// One configured audio input (interface, e-drum USB audio, USB mic…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InputConfig {
    pub device_id: String,
    pub name: String,
    /// First hardware channel (0-based) routed to monitor/recording.
    pub first_channel: u16,
    pub stereo: bool,
    pub monitor: bool,
    pub gain_db: f32,
    /// Armed for recording: the next take records this input.
    #[serde(default)]
    pub armed: bool,
}

/// An input the phone app recorded from, and its channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhoneInput {
    /// The system's name for it, the same after it was unplugged.
    pub id: String,
    pub name: String,
    pub channels: u16,
    /// First channel that is recorded (0-based).
    pub first_channel: u16,
    /// The next channel too, as the right side.
    pub stereo: bool,
}

/// Most inputs the phone app remembers the channels of.
const MAX_PHONE_INPUTS: usize = 16;

/// MIDI e-drum setup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct DrumSettings {
    pub port_id: Option<String>,
    pub brand: String,
    /// Note map (preset of the brand, refined by MIDI learn).
    pub map: joshua_midi::NoteMap,
}

impl Default for DrumSettings {
    fn default() -> Self {
        Self { port_id: None, brand: "generic".into(), map: joshua_midi::NoteMap::default() }
    }
}

/// Most audio inputs kept in the settings.
pub const MAX_INPUTS: usize = joshua_engine::input::MAX_INPUTS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Settings {
    pub workspace: Option<PathBuf>,
    pub locale: Option<String>,
    pub separator: SeparatorChoice,
    /// How the instruments of new separations are stored. Written only if it
    /// is not the default, so that older versions can still read the file.
    #[serde(skip_serializing_if = "is_default")]
    pub stem_format: StemFormat,
    pub output_device: Option<String>,
    /// LALAL.AI license key. Never sent to the UI.
    pub cloud_key: Option<String>,
    pub inputs: Vec<InputConfig>,
    pub drums: DrumSettings,
    /// Manual fine-tuning of take alignment, in milliseconds (positive moves
    /// takes earlier), on top of the measured device latency.
    pub record_offset_ms: f32,
    /// Phone app: the input the user chose. Without one, or while it is not
    /// connected, the system chooses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_input: Option<String>,
    /// Phone app: inputs that were used, the last one first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub phone_inputs: Vec<PhoneInput>,
    /// Phone app: format and texts of the last video.
    #[serde(skip_serializing_if = "is_default")]
    pub phone_video: VideoChoices,
    /// Where exports go; `None` = `<workspace>/Exports`.
    pub export_dir: Option<PathBuf>,
    /// Linux AppImage: menu entry wanted (`None` = not asked yet).
    pub desktop_entry: Option<bool>,
    /// Tell the user when a newer release is published.
    pub update_check: bool,
    /// A release the user chose not to be told about again.
    pub skipped_version: Option<String>,
    /// Balance the takes against the original instruments after recording.
    pub auto_balance: bool,
    /// Look up the lyrics of every song in the background (LRCLIB), so they
    /// are ready when Lyrics is switched on.
    pub lyrics_auto: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            workspace: None,
            locale: None,
            separator: SeparatorChoice::Studio,
            stem_format: StemFormat::default(),
            output_device: None,
            cloud_key: None,
            inputs: Vec::new(),
            drums: DrumSettings::default(),
            record_offset_ms: 0.0,
            phone_input: None,
            phone_inputs: Vec::new(),
            phone_video: VideoChoices::default(),
            export_dir: None,
            desktop_entry: None,
            update_check: true,
            skipped_version: None,
            auto_balance: false,
            lyrics_auto: false,
        }
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl Settings {
    /// Loads settings; any problem (missing, oversized, corrupt) yields defaults.
    pub fn load(path: &Path) -> Self {
        let Ok(file) = joshua_core::security::open_regular(path) else { return Self::default() };
        let mut text = String::new();
        if file.take(MAX_SETTINGS_BYTES + 1).read_to_string(&mut text).is_err()
            || text.len() as u64 > MAX_SETTINGS_BYTES
        {
            return Self::default();
        }
        let mut s: Self = serde_json::from_str(&text).unwrap_or_default();
        s.sanitize();
        s
    }

    /// Atomically writes the settings file. It is created readable only by
    /// the user from the first byte (it may hold an API key).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let dir = path.parent().ok_or_else(|| std::io::Error::other("no parent directory"))?;
        std::fs::create_dir_all(dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("settings.json");
        joshua_core::security::atomic_write(dir, name, &json, true).map_err(|e| std::io::Error::other(e.to_string()))
    }

    /// Puts an input of the phone app first in the list of the used ones.
    pub fn remember_phone_input(&mut self, input: PhoneInput) {
        self.phone_inputs.retain(|i| i.id != input.id);
        self.phone_inputs.insert(0, input);
        self.phone_inputs.truncate(MAX_PHONE_INPUTS);
    }

    fn sanitize(&mut self) {
        if self.locale.as_deref().is_some_and(|l| !LOCALES.contains(&l)) {
            self.locale = None;
        }
        if self.workspace.as_deref().is_some_and(|w| !w.is_absolute()) {
            self.workspace = None;
        }
        if self.output_device.as_deref().is_some_and(|d| d.len() > 512) {
            self.output_device = None;
        }
        #[cfg(desktop)]
        if self.cloud_key.as_deref().is_some_and(|k| !joshua_ai::cloud::is_plausible_key(k)) {
            self.cloud_key = None;
        }
        self.inputs.truncate(MAX_INPUTS);
        self.inputs.retain(|i| i.device_id.len() <= 512 && i.name.len() <= 512);
        for i in &mut self.inputs {
            i.first_channel = i.first_channel.min(63);
            if !i.gain_db.is_finite() {
                i.gain_db = 0.0;
            }
            i.gain_db = i.gain_db.clamp(-60.0, 12.0);
        }
        if self.phone_input.as_deref().is_some_and(|id| id.len() > 512) {
            self.phone_input = None;
        }
        self.phone_inputs.retain(|i| i.id.len() <= 512 && i.name.len() <= 512);
        self.phone_inputs.truncate(MAX_PHONE_INPUTS);
        self.phone_video = std::mem::take(&mut self.phone_video).cleaned();
        if self.drums.port_id.as_deref().is_some_and(|p| p.len() > 512) {
            self.drums.port_id = None;
        }
        self.drums.map.notes.retain(|n, _| *n <= 127);
    }
}

#[cfg(test)]
mod tests {
    use joshua_core::video_edit::VideoFormat;

    use super::*;

    #[test]
    fn round_trip_and_sanitize() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = Settings { locale: Some("de".into()), workspace: Some(dir.path().to_path_buf()), ..Default::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);

        std::fs::write(&path, r#"{"locale":"xx","workspace":"relative/path","cloudKey":"bad key!"}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!((s.locale, s.workspace, s.cloud_key), (None, None, None));

        std::fs::write(&path, r#"{"separator":"auto"}"#).unwrap();
        assert_eq!(Settings::load(&path).separator, SeparatorChoice::Studio, "old settings migrate");

        // An older version refuses names it does not know: the default stays out.
        let s = Settings { stem_format: StemFormat::Wav, ..Default::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).stem_format, StemFormat::Wav);
        Settings::default().save(&path).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("stemFormat"));

        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        std::fs::write(&path, vec![b' '; 100_000]).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
    }

    #[test]
    fn inputs_of_the_phone_are_remembered_once_and_not_for_ever() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let input = |n: usize, first_channel| PhoneInput {
            id: format!("usb-{n}"),
            name: format!("Interface {n}"),
            channels: 4,
            first_channel,
            stereo: false,
        };
        let mut s = Settings { phone_input: Some("usb-3".into()), ..Default::default() };
        (0..20).for_each(|n| s.remember_phone_input(input(n, 0)));
        s.remember_phone_input(input(10, 2));
        assert_eq!((s.phone_inputs.len(), &s.phone_inputs[0]), (MAX_PHONE_INPUTS, &input(10, 2)));
        assert_eq!(s.phone_inputs.iter().filter(|i| i.id == "usb-10").count(), 1);
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        // Desktop files stay readable for older versions.
        Settings::default().save(&path).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("phoneInput"));
    }

    #[test]
    fn the_last_video_is_remembered_only_once_there_was_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        Settings::default().save(&path).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("phoneVideo"), "older versions can read it");
        let phone_video = VideoChoices {
            format: VideoFormat::Vertical,
            title: true,
            line: "Bateria 🥁".into(),
            ..Default::default()
        };
        let s = Settings { phone_video, ..Default::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        std::fs::write(&path, r#"{"phoneVideo":{"line":"a\nb\u202ec"}}"#).unwrap();
        assert_eq!(Settings::load(&path).phone_video.line, "a bc");
    }

    #[cfg(unix)]
    #[test]
    fn settings_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        Settings::default().save(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
