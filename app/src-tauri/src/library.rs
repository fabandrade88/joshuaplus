//! Changes to the songs of the library that something else may be writing at
//! the same moment: a separation that has just finished, a take, or the
//! autosave of the open song. Each of them reads a song's project file and
//! writes it back whole while holding `AppState::current`, and so does this
//! module; otherwise the later one would undo what the other had written.

use joshua_core::project::SongProject;
use joshua_core::workspace::Workspace;

use crate::error::ApiResult;
use crate::state::{AppState, lock};

/// Files a song into a folder, or into none.
pub fn move_song(state: &AppState, id: &str, folder: Option<&str>) -> ApiResult<()> {
    let _changing = lock(&state.folder_lock);
    set_folder(state, &state.workspace()?, id, folder)
}

/// Deletes a folder. Its songs stay in the library.
pub fn delete_folder(state: &AppState, id: &str) -> ApiResult<()> {
    let _changing = lock(&state.folder_lock);
    let ws = state.workspace()?;
    // One by one: the open song is not kept waiting for a list of hundreds.
    for song in ws.list_songs()?.iter().filter(|s| s.folder.as_deref() == Some(id)) {
        set_folder(state, &ws, &song.id, None)?;
    }
    Ok(ws.delete_folder(id)?)
}

fn set_folder(state: &AppState, ws: &Workspace, id: &str, folder: Option<&str>) -> ApiResult<()> {
    update(state, id, || ws.move_song(id, folder), |open, saved| open.folder.clone_from(&saved.folder))?;
    Ok(())
}

/// Renames a song; returns the title it has now.
pub fn rename_song(state: &AppState, id: &str, title: &str) -> ApiResult<String> {
    let ws = state.workspace()?;
    let rename = || ws.rename_song(id, title);
    let saved = update(state, id, rename, |open, saved| {
        open.title.clone_from(&saved.title);
        open.title_edited = true;
    })?;
    Ok(saved.title)
}

/// Runs `write`, which changes the song on disk, and lets `follow` repeat the
/// change in the open song, whose autosave would undo it.
fn update(
    state: &AppState,
    id: &str,
    write: impl FnOnce() -> joshua_core::Result<SongProject>,
    follow: impl FnOnce(&mut SongProject, &SongProject),
) -> ApiResult<SongProject> {
    let mut current = lock(&state.current);
    let saved = write()?;
    if let Some(open) = current.as_mut().filter(|s| s.project.id == id) {
        follow(&mut open.project, &saved);
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use joshua_core::StereoBuffer;
    use joshua_core::import::{ImportOptions, import_song};
    use joshua_core::separation::StemFormat;
    use joshua_core::wav::write_stereo_wav;

    use super::*;
    use crate::jobs::JobQueue;
    use crate::state::LoadedSong;
    use crate::ticker::flush_dirty;

    /// The phone app with `count` songs, the first one open in the mixer.
    fn phone(count: u32) -> (tempfile::TempDir, AppState, Workspace, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Default::default()).unwrap();
        let cancel = AtomicBool::new(false);
        let opts = ImportOptions {
            separator: None,
            stem_format: StemFormat::Flac,
            folder: None,
            progress: &|_, _| {},
            cancel: &cancel,
        };
        let songs: Vec<_> = (0..count)
            .map(|n| {
                let path = dir.path().join(format!("song {n}.wav"));
                let tone = (0..22_050).map(|i| (i as f32 * 0.06).sin() * 0.4).collect();
                write_stereo_wav(&path, &StereoBuffer::from_mono(22_050, tone).unwrap()).unwrap();
                import_song(&ws, &path, &opts).unwrap()
            })
            .collect();
        let state =
            AppState::new(dir.path().join("settings.json"), dir.path().join("models"), JobQueue::default(), true);
        state.open_phone_library(&dir.path().join("ws")).unwrap();
        let ids = songs.iter().map(|s| s.id.clone()).collect();
        let project = songs[0].clone();
        *lock(&state.current) = Some(LoadedSong { project, dirty: false, superseded: false, session_rate: 22_050 });
        (dir, state, ws, ids)
    }

    /// The song on disk, after the autosave of the open one.
    fn stored(state: &AppState, ws: &Workspace, id: &str) -> SongProject {
        if let Some(open) = lock(&state.current).as_mut() {
            open.dirty = true;
        }
        flush_dirty(state);
        ws.load_project(id).unwrap()
    }

    #[test]
    fn the_autosave_of_the_open_song_does_not_move_it_back() {
        let (_dir, state, ws, songs) = phone(1);
        let list = ws.create_folder("Sunday", "amber").unwrap().id;
        // Changed in the mixer and not saved yet.
        if let Some(open) = lock(&state.current).as_mut() {
            open.project.song_gain_db = -6.0;
            open.dirty = true;
        }
        move_song(&state, &songs[0], Some(&list)).unwrap();
        let song = stored(&state, &ws, &songs[0]);
        assert_eq!((song.folder.as_deref(), song.song_gain_db), (Some(list.as_str()), -6.0));

        assert_eq!(rename_song(&state, &songs[0], " Oceans ").unwrap(), "Oceans");
        let song = stored(&state, &ws, &songs[0]);
        assert_eq!((song.title.as_str(), song.folder.as_deref()), ("Oceans", Some(list.as_str())));

        assert!(move_song(&state, &songs[0], Some("missing")).is_err());
        assert_eq!(stored(&state, &ws, &songs[0]).folder.as_deref(), Some(list.as_str()), "nothing half done");
    }

    #[test]
    fn a_song_whose_instruments_have_just_arrived_can_be_moved() {
        let (_dir, state, ws, songs) = phone(1);
        let list = ws.create_folder("Sunday", "amber").unwrap().id;
        // The separation wrote the song on disk; the mixer has the old one.
        let mut separated = ws.load_project(&songs[0]).unwrap();
        separated.separator = "neural".into();
        ws.save_project(&separated).unwrap();
        if let Some(open) = lock(&state.current).as_mut() {
            open.superseded = true;
        }
        move_song(&state, &songs[0], Some(&list)).unwrap();
        let song = stored(&state, &ws, &songs[0]);
        assert_eq!((song.separator.as_str(), song.folder.as_deref()), ("neural", Some(list.as_str())));
    }

    #[test]
    fn moving_waits_for_whoever_is_writing_the_song() {
        let (_dir, state, ws, songs) = phone(1);
        let list = ws.create_folder("Sunday", "amber").unwrap().id;
        std::thread::scope(|scope| {
            let current = lock(&state.current);
            let mut take = ws.load_project(&songs[0]).unwrap();
            let moving = scope.spawn(|| move_song(&state, &songs[0], Some(&list)));
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert!(!moving.is_finished());
            take.song_gain_db = -3.0;
            ws.save_project(&take).unwrap();
            drop(current);
            moving.join().unwrap().unwrap();
        });
        let song = ws.load_project(&songs[0]).unwrap();
        assert_eq!((song.song_gain_db, song.folder.as_deref()), (-3.0, Some(list.as_str())));
    }

    #[test]
    fn deleting_a_list_keeps_its_songs() {
        let (_dir, state, ws, songs) = phone(3);
        let sunday = ws.create_folder("Sunday", "amber").unwrap().id;
        let band = ws.create_folder("Band", "rose").unwrap().id;
        move_song(&state, &songs[0], Some(&sunday)).unwrap();
        move_song(&state, &songs[1], Some(&sunday)).unwrap();
        move_song(&state, &songs[2], Some(&band)).unwrap();

        delete_folder(&state, &sunday).unwrap();
        assert_eq!(stored(&state, &ws, &songs[0]).folder, None, "the open one too");
        assert_eq!(ws.load_project(&songs[1]).unwrap().folder, None);
        assert_eq!(ws.load_project(&songs[2]).unwrap().folder.as_deref(), Some(band.as_str()));
        assert_eq!(ws.list_folders().unwrap().len(), 1);
        assert!(delete_folder(&state, &sunday).is_err(), "gone already");
    }
}
