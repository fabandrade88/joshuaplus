//! Stand-in for the phone app in a window on a computer (`pnpm phone`). There
//! is no lock screen and no audio session; a picked folder is an ordinary
//! one, and its path is the bookmark.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, UNIX_EPOCH};

use joshua_core::CoreError;
use joshua_core::security::{allowed_extension, create_exclusive, ensure_inside, open_regular, read_limited};
use joshua_core::test_card::test_card;
use joshua_core::video_edit::Look;
use joshua_engine::input::{InputDeviceInfo, list_input_devices};
use tauri::AppHandle;

use super::{
    AudioInput, CameraView, FilmCount, FilmRange, FilmShape, FolderFile, InputChange, MAX_DEPTH, MAX_ENTRIES,
    MAX_FILES, NowPlaying, PickedFolder, RemoteCommand, SoundDelay, VideoParts, max_bytes, unavailable,
};
use crate::error::{ApiError, ApiResult};
use crate::state::lock;

pub fn set_now_playing(_app: &AppHandle, _song: Option<&NowPlaying>) -> ApiResult<()> {
    Ok(())
}

pub fn set_has_next(_app: &AppHandle, _has_next: bool) -> ApiResult<()> {
    Ok(())
}

pub fn on_remote_command(_app: &AppHandle, _handler: impl Fn(RemoteCommand) + Send + Sync + 'static) -> ApiResult<()> {
    Ok(())
}

pub fn set_output(_app: &AppHandle, _open: bool) -> ApiResult<()> {
    Ok(())
}

pub fn in_background() -> bool {
    false
}

pub fn begin_task(_app: &AppHandle) -> Option<u32> {
    None
}

pub fn end_task(_app: &AppHandle, _id: u32) {}

/// A computer has no share sheet: shows the file in its folder instead.
pub fn share_file(_app: &AppHandle, path: &Path) -> ApiResult<()> {
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|_| ApiError::new("io", "could not show the file"))
}

pub fn request_microphone(_app: &AppHandle) -> ApiResult<bool> {
    Ok(true)
}

pub fn free_memory(_app: &AppHandle) -> ApiResult<u64> {
    Ok(u64::MAX)
}

/// The input of the last recording session.
static INPUT: Mutex<Option<String>> = Mutex::new(None);

pub fn set_recording_session(_app: &AppHandle, _recording: bool, input: Option<&str>) -> ApiResult<InputChange> {
    *lock(&INPUT) = input.map(str::to_owned);
    Ok(InputChange::default())
}

/// The audio engine notices it by itself.
pub fn take_inputs_changed() -> bool {
    false
}

// A computer films in the desktop app. Here the camera is a stand-in as well:
// it shows nothing, and its film only says how long it is. Its pictures are a
// test card, which is enough to try the screens of a filmed take.

const PICTURES_PER_SEC: f64 = 30.0;
/// As far apart as the moments where a film of the iPhone can be cut.
const COPIED_FROM_EVERY: f64 = 0.5;

/// The film that is being made, and when it began.
static FILMING: Mutex<Option<(PathBuf, f64)>> = Mutex::new(None);

fn no_camera() -> ApiError {
    ApiError::new("no_camera", "no camera on this system")
}

pub fn open_camera(_app: &AppHandle, front: bool) -> ApiResult<CameraView> {
    if cfg!(mobile) { Err(no_camera()) } else { Ok(CameraView { front, can_flip: true }) }
}

pub fn close_camera(_app: &AppHandle) -> ApiResult<()> {
    Ok(())
}

pub fn start_filming(app: &AppHandle, to: &Path) -> ApiResult<f64> {
    if cfg!(mobile) {
        return Err(no_camera());
    }
    let now = host_time(app)?;
    *lock(&FILMING) = Some((to.to_path_buf(), now));
    Ok(now)
}

pub fn stop_filming(app: &AppHandle) -> ApiResult<FilmCount> {
    let (to, since) = lock(&FILMING).take().ok_or_else(unavailable)?;
    let secs = host_time(app)? - since;
    write_film(&to, secs)?;
    Ok(FilmCount { pictures: (secs * PICTURES_PER_SEC) as u32, left_out: 0 })
}

fn write_film(to: &Path, secs: f64) -> ApiResult<()> {
    create_exclusive(to, false)?.write_all(secs.to_string().as_bytes()).map_err(CoreError::from)?;
    Ok(())
}

fn read_film(film: &Path) -> ApiResult<f64> {
    let text = read_limited(film, 64)?;
    let secs = std::str::from_utf8(&text).ok().and_then(|t| t.parse().ok());
    secs.ok_or_else(|| ApiError::new("io", "not a film of this stand-in"))
}

pub fn camera_stopped() -> bool {
    false
}

pub fn sound_delay(_app: &AppHandle) -> Option<SoundDelay> {
    None
}

pub fn host_time(_app: &AppHandle) -> ApiResult<f64> {
    static START: OnceLock<Instant> = OnceLock::new();
    Ok(START.get_or_init(Instant::now).elapsed().as_secs_f64())
}

pub fn film_shape(_app: &AppHandle, film: &Path) -> ApiResult<FilmShape> {
    Ok(FilmShape { width: 1_920, height: 1_080, secs: read_film(film)? })
}

pub fn film_range(_app: &AppHandle, film: &Path, at: f64, copied: bool) -> ApiResult<FilmRange> {
    let to = read_film(film)?;
    let step = if copied { COPIED_FROM_EVERY } else { 1.0 / PICTURES_PER_SEC };
    Ok(FilmRange { from: (at.clamp(0.0, to) / step).floor() * step, to })
}

pub fn film_still(app: &AppHandle, film: &Path, at: f64, look: Option<&Look>, side: u32) -> ApiResult<String> {
    let FilmShape { width, height, secs } = film_shape(app, film)?;
    Ok(test_card((width, height), at / secs, look, side)?)
}

pub fn make_video(
    _app: &AppHandle,
    _parts: &VideoParts<'_>,
    _to: &Path,
    _progress: impl Fn(f32) + Send + Sync + 'static,
) -> ApiResult<()> {
    Err(unavailable())
}

pub fn cancel_video(_app: &AppHandle) -> ApiResult<()> {
    Ok(())
}

pub fn encode_sound(
    _app: &AppHandle,
    _sound: &Path,
    _to: &Path,
    _progress: impl Fn(f32) + Send + Sync + 'static,
) -> ApiResult<()> {
    Err(unavailable())
}

pub fn play_video(_app: &AppHandle, _path: &Path) -> ApiResult<()> {
    Err(unavailable())
}

pub fn audio_inputs(_app: &AppHandle) -> ApiResult<Vec<AudioInput>> {
    let devices = list_input_devices();
    let wanted = lock(&INPUT).clone();
    let active = devices.iter().position(|d| Some(&d.id) == wanted.as_ref());
    let active = active.or(devices.iter().position(|d| d.is_default));
    let input = |(i, d): (usize, InputDeviceInfo)| AudioInput {
        id: d.id,
        name: d.name,
        active: Some(i) == active,
        device: None,
    };
    Ok(devices.into_iter().enumerate().map(input).collect())
}

#[cfg(desktop)]
pub fn pick_folder(app: &AppHandle) -> ApiResult<Option<PickedFolder>> {
    use tauri_plugin_dialog::DialogExt;
    let Some(picked) = app.dialog().file().blocking_pick_folder() else { return Ok(None) };
    let path = picked.into_path().map_err(|_| ApiError::invalid("not a folder"))?;
    let library = crate::phone::library_dir(app).map_err(|_| ApiError::no_workspace())?;
    remember(&path, &library).map(Some)
}

#[cfg(not(desktop))]
pub fn pick_folder(_app: &AppHandle) -> ApiResult<Option<PickedFolder>> {
    Err(unavailable())
}

/// The app's own library is not a folder to copy songs from.
fn remember(path: &Path, library: &Path) -> ApiResult<PickedFolder> {
    let path = path.canonicalize().map_err(|_| denied())?;
    if library.canonicalize().is_ok_and(|own| own.starts_with(&path) || path.starts_with(&own)) {
        return Err(CoreError::from(joshua_core::error::RejectReason::NestedWorkspace).into());
    }
    let bookmark = path.to_str().ok_or_else(|| ApiError::invalid("folder name is not text"))?.to_owned();
    let name = path.file_name().map_or_else(|| bookmark.clone(), |n| n.to_string_lossy().into_owned());
    Ok(PickedFolder { bookmark, name })
}

pub fn renew_folder(_app: &AppHandle, _bookmark: &str) -> ApiResult<Option<PickedFolder>> {
    Ok(None)
}

pub fn list_folder(_app: &AppHandle, bookmark: &str) -> ApiResult<Vec<FolderFile>> {
    walk(&open_folder(bookmark)?, MAX_FILES, MAX_ENTRIES)
}

/// Only Android has files without a path.
pub fn file_name(_app: &AppHandle, _address: &str) -> ApiResult<String> {
    Err(ApiError::invalid("not a file"))
}

pub fn copy_file(_app: &AppHandle, _address: &str, _to: &Path) -> ApiResult<()> {
    Err(unavailable())
}

pub fn copy_from_folder(_app: &AppHandle, bookmark: &str, path: &str, to: &Path) -> ApiResult<()> {
    copy(&open_folder(bookmark)?, path, to)
}

fn denied() -> ApiError {
    ApiError::new("folder_denied", "the folder cannot be opened")
}

fn open_folder(bookmark: &str) -> ApiResult<PathBuf> {
    let path = Path::new(bookmark);
    if !path.is_absolute() {
        return Err(denied());
    }
    path.canonicalize().ok().filter(|p| p.is_dir()).ok_or_else(denied)
}

/// The audio files below `root`. Links are not followed, and a folder inside
/// that cannot be read is left out.
fn walk(root: &Path, max_files: usize, max_entries: usize) -> ApiResult<Vec<FolderFile>> {
    let mut files = Vec::new();
    let mut seen = 0;
    let mut waiting = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = waiting.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) if depth == 0 => return Err(denied()),
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > max_entries || files.len() >= max_files {
                return Ok(files);
            }
            let (Ok(name), Ok(kind)) = (entry.file_name().into_string(), entry.file_type()) else { continue };
            if name.starts_with('.') {
                continue;
            }
            let path = format!("{prefix}{name}");
            if kind.is_dir() && depth < MAX_DEPTH {
                waiting.push((entry.path(), format!("{path}/"), depth + 1));
            } else if kind.is_file()
                && allowed_extension(Path::new(&name)).is_ok()
                && let Ok(meta) = entry.metadata()
            {
                let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
                files.push(FolderFile { path, bytes: meta.len(), modified_unix: modified.map_or(0, |d| d.as_secs()) });
            }
        }
    }
    Ok(files)
}

fn copy(root: &Path, path: &str, to: &Path) -> ApiResult<()> {
    let from = root.join(path);
    let mut file = open_regular(&from).map_err(read_error)?;
    ensure_inside(root, &from).map_err(read_error)?;
    if file.metadata().map_err(CoreError::from)?.len() > max_bytes() {
        return Err(ApiError::new("too_large", "larger than the app accepts"));
    }
    let mut target = create_exclusive(to, false)?;
    fill(&mut file, &mut target).inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

fn fill(from: &mut File, to: &mut File) -> ApiResult<()> {
    io::copy(from, to).map_err(CoreError::from)?;
    Ok(())
}

fn read_error(e: CoreError) -> ApiError {
    match &e {
        CoreError::Io(io) if io.kind() == io::ErrorKind::NotFound => {
            ApiError::new("file_gone", "the file is no longer in the folder")
        }
        CoreError::Io(io) if io.kind() == io::ErrorKind::PermissionDenied => denied(),
        _ => e.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, name: &str) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name).unwrap();
    }

    fn names(root: &Path) -> Vec<String> {
        let mut names: Vec<_> = walk(root, 100, 1_000).unwrap().into_iter().map(|f| f.path).collect();
        names.sort();
        names
    }

    #[test]
    fn a_folder_lists_its_songs_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.mp3", "Banda/Só Hoje.FLAC", "Banda/letra.txt", ".hidden.mp3", ".cache/x.mp3", "Banda/._b.mp3"]
        {
            write(dir.path(), name);
        }
        assert_eq!(names(dir.path()), ["Banda/Só Hoje.FLAC", "b.mp3"]);
        let file = walk(dir.path(), 100, 1_000).unwrap().into_iter().find(|f| f.path == "b.mp3").unwrap();
        assert_eq!(file.bytes, 5);
        assert!(file.modified_unix > 1_600_000_000);
    }

    #[test]
    fn big_and_deep_folders_are_cut_off() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..30 {
            write(dir.path(), &format!("{i}.mp3"));
        }
        assert_eq!(walk(dir.path(), 10, 1_000).unwrap().len(), 10);
        assert!(walk(dir.path(), 100, 12).unwrap().len() <= 12);
        let deep = tempfile::tempdir().unwrap();
        write(deep.path(), &format!("{}ok.mp3", "d/".repeat(MAX_DEPTH)));
        write(deep.path(), &format!("{}far.mp3", "d/".repeat(MAX_DEPTH + 1)));
        assert_eq!(names(deep.path()), [format!("{}ok.mp3", "d/".repeat(MAX_DEPTH))]);
    }

    #[cfg(unix)]
    #[test]
    fn links_never_lead_out_of_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (root, outside) = (dir.path().join("root"), dir.path().join("outside"));
        write(&outside, "secret.mp3");
        write(&root, "mine.mp3");
        std::os::unix::fs::symlink(&outside, root.join("folder")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.mp3"), root.join("link.mp3")).unwrap();
        assert_eq!(names(&root), ["mine.mp3"]);
        let to = dir.path().join("copy.mp3");
        assert_eq!(copy(&root, "link.mp3", &to).unwrap_err().code, "symlink");
        assert_eq!(copy(&root, "folder/secret.mp3", &to).unwrap_err().code, "outside_workspace");
        assert!(!to.exists());
    }

    #[test]
    fn a_copy_never_replaces_a_file_and_says_what_went_wrong() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "in/song.mp3");
        let (root, to) = (dir.path().join("in"), dir.path().join("copy.mp3"));
        copy(&root, "song.mp3", &to).unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "in/song.mp3");
        assert!(copy(&root, "song.mp3", &to).is_err());
        assert_eq!(fs::read_to_string(&to).unwrap(), "in/song.mp3");
        assert_eq!(copy(&root, "gone.mp3", &dir.path().join("b.mp3")).unwrap_err().code, "file_gone");
        assert_eq!(open_folder(dir.path().join("gone").to_str().unwrap()).unwrap_err().code, "folder_denied");
        assert_eq!(open_folder("relative").unwrap_err().code, "folder_denied");
    }

    #[test]
    fn the_library_itself_is_not_a_folder_to_import_from() {
        let dir = tempfile::tempdir().unwrap();
        let (library, music) = (dir.path().join("library"), dir.path().join("Músicas"));
        fs::create_dir_all(library.join("songs")).unwrap();
        fs::create_dir(&music).unwrap();
        assert_eq!(remember(&music, &library).unwrap().name, "Músicas");
        for own in [dir.path(), &library, &library.join("songs")] {
            assert_eq!(remember(own, &library).unwrap_err().code, "nested_workspace");
        }
    }
}
