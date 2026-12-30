//! Android: no MIDI ports yet. The app has no use for them on a phone, and
//! what an iPhone and a computer do in Rust needs Java there.

use serde::Serialize;

use crate::MidiError;
use crate::message::MidiMessage;

/// See `device.rs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MidiPortInfo {
    pub id: String,
    pub name: String,
}

/// # Errors
/// Never: there are none.
pub fn list_inputs() -> Result<Vec<MidiPortInfo>, MidiError> {
    Ok(Vec::new())
}

#[derive(Debug)]
pub struct MidiConnection {
    pub port: MidiPortInfo,
}

impl MidiConnection {
    /// # Errors
    /// Always.
    pub fn open(_id: &str, _on_message: impl FnMut(u64, MidiMessage) + Send + 'static) -> Result<Self, MidiError> {
        Err(MidiError::PortNotFound)
    }
}
