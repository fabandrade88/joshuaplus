//! How much the app keeps. The numbers are here and nowhere else: the
//! interface gets them with [`crate::commands::AppInfo`]. They only hold back
//! what is new, so nothing the user has is ever taken away or locked.

use std::collections::HashSet;

use serde::Serialize;

use crate::error::{ApiError, ApiResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    /// Songs that have separated instruments at the same time.
    pub separated_songs: Option<usize>,
    /// Playlists.
    pub lists: Option<usize>,
    /// Recordings of a song. All inputs that a computer records at once are
    /// one recording.
    pub takes: usize,
}

const PHONE: Limits = Limits { separated_songs: Some(10), lists: Some(2), takes: 5 };
const COMPUTER: Limits = Limits { separated_songs: None, lists: None, takes: 10 };

impl Limits {
    pub fn of(phone: bool) -> Self {
        if phone { PHONE } else { COMPUTER }
    }

    /// Whether `song` may be separated next to the `others`, which are the
    /// separated songs and the ones that are about to be.
    pub fn allow_separation(self, song: &str, others: &HashSet<String>) -> ApiResult<()> {
        match self.separated_songs {
            Some(most) if !others.contains(song) && others.len() >= most => {
                Err(ApiError::new("separated_limit", "too many separated songs"))
            }
            _ => Ok(()),
        }
    }

    /// Whether there may be one more playlist than there are.
    pub fn allow_list(self, lists: usize) -> ApiResult<()> {
        match self.lists {
            Some(most) if lists >= most => Err(ApiError::new("list_limit", "too many playlists")),
            _ => Ok(()),
        }
    }

    /// Whether a song with `takes` recordings may get another one. It is asked
    /// before recording and never after: what was played is always saved.
    pub fn allow_take(self, takes: usize) -> ApiResult<()> {
        if takes < self.takes { Ok(()) } else { Err(ApiError::new("take_limit", "delete a take first")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(n: usize) -> HashSet<String> {
        (0..n).map(|i| format!("song-{i}")).collect()
    }

    #[test]
    fn a_phone_separates_ten_songs_and_not_one_more() {
        let limits = Limits::of(true);
        assert!(limits.allow_separation("new", &songs(9)).is_ok());
        assert_eq!(limits.allow_separation("new", &songs(10)).unwrap_err().code, "separated_limit");
        // More than ten, from before there was a limit: they stay, and one of
        // them is not counted as new.
        assert!(limits.allow_separation("song-3", &songs(14)).is_ok());
        assert!(limits.allow_separation("new", &songs(14)).is_err());
    }

    #[test]
    fn a_phone_keeps_two_playlists() {
        assert!(Limits::of(true).allow_list(1).is_ok());
        assert_eq!(Limits::of(true).allow_list(2).unwrap_err().code, "list_limit");
    }

    #[test]
    fn a_song_keeps_five_recordings_on_a_phone_and_ten_on_a_computer() {
        for (phone, most) in [(true, 5), (false, 10)] {
            assert!(Limits::of(phone).allow_take(most - 1).is_ok());
            assert_eq!(Limits::of(phone).allow_take(most).unwrap_err().code, "take_limit");
        }
    }

    #[test]
    fn a_computer_separates_and_lists_without_limits() {
        assert!(Limits::of(false).allow_separation("new", &songs(500)).is_ok());
        assert!(Limits::of(false).allow_list(150).is_ok());
    }
}
