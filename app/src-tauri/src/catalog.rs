//! Songs in the user's own folders (phone app): lists them, and copies one
//! into the library when the user opens or separates it. The rules are in
//! [`joshua_core::catalog`]; this is the part that talks to the system, the
//! import queue and the interface.
//!
//! The interface knows a folder by its id and a song by its path in the
//! catalogue. What opens the folder never leaves this side.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

use joshua_core::catalog::{Bookmark, Catalog, Changes, FolderListing, FolderSong, Import, find_imported, title_of};
use joshua_core::import::PendingCopy;
use joshua_core::project::SongProject;
use joshua_core::security::allowed_extension;
use joshua_core::workspace::Workspace;
use joshua_core::{CoreError, RejectReason};
use serde::Serialize;
use tauri::AppHandle;

use crate::error::{ApiError, ApiResult};
use crate::jobs::Origin;
use crate::native::{self, FolderFile, PickedFolder};
use crate::phone::phone_state;
use crate::state::{AppState, lock};

/// Most songs copied out of folders at the same time.
const MAX_COPIES: usize = 8;

/// What the catalogue needs from the system. Every call may block: a file
/// that is only in the cloud is downloaded first.
trait FolderAccess {
    fn pick(&self) -> ApiResult<Option<PickedFolder>>;
    /// A new bookmark, if the folder was moved or renamed.
    fn renew(&self, bookmark: &str) -> ApiResult<Option<PickedFolder>>;
    fn list(&self, bookmark: &str) -> ApiResult<Vec<FolderFile>>;
    fn copy(&self, bookmark: &str, path: &str, to: &Path) -> ApiResult<()>;
}

impl FolderAccess for AppHandle {
    fn pick(&self) -> ApiResult<Option<PickedFolder>> {
        native::pick_folder(self)
    }

    fn renew(&self, bookmark: &str) -> ApiResult<Option<PickedFolder>> {
        native::renew_folder(self, bookmark)
    }

    fn list(&self, bookmark: &str) -> ApiResult<Vec<FolderFile>> {
        native::list_folder(self, bookmark)
    }

    fn copy(&self, bookmark: &str, path: &str, to: &Path) -> ApiResult<()> {
        native::copy_from_folder(self, bookmark, path, to)
    }
}

/// A copy in the import queue, and who waits for its song.
#[derive(Debug)]
struct Waiting {
    folder: String,
    file: FolderSong,
    done: Sender<ApiResult<String>>,
}

/// Shared by the commands and the import worker.
#[derive(Debug, Default)]
pub struct FolderImports {
    /// Held while the catalogue is read, changed and written.
    file: Mutex<()>,
    /// Songs (folder, path) being copied or imported.
    running: Mutex<HashSet<(String, String)>>,
    /// Copies in the import queue.
    waiting: Mutex<HashMap<PathBuf, Waiting>>,
}

/// Takes its song out of [`FolderImports::running`] however the import ends.
struct Running<'a> {
    imports: &'a FolderImports,
    key: (String, String),
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        lock(&self.imports.running).remove(&self.key);
    }
}

impl FolderImports {
    fn start(&self, folder: &str, path: &str) -> ApiResult<Running<'_>> {
        let key = (folder.to_owned(), path.to_owned());
        let mut running = lock(&self.running);
        if running.len() >= MAX_COPIES || !running.insert(key.clone()) {
            return Err(ApiError::new("catalog_busy", "songs are still being copied"));
        }
        Ok(Running { imports: self, key })
    }

    /// Changes the catalogue file.
    fn change<T>(&self, ws: &Workspace, change: impl FnOnce(&mut Catalog) -> joshua_core::Result<T>) -> ApiResult<T> {
        let _file = lock(&self.file);
        let apply = || {
            let mut catalog = Catalog::load(ws)?;
            let result = change(&mut catalog)?;
            catalog.save(ws)?;
            Ok(result)
        };
        apply().map_err(catalog_error)
    }
}

/// What a scan of a folder found.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Scan {
    folder: String,
    name: String,
    #[serde(flatten)]
    changes: Changes,
}

impl Scan {
    fn of(catalog: &Catalog, folder: String, changes: Changes) -> Self {
        let name = catalog.folder(&folder).map(|f| f.name.clone()).unwrap_or_default();
        Self { folder, name, changes }
    }
}

fn catalog_error(e: CoreError) -> ApiError {
    match e {
        CoreError::Rejected(RejectReason::TooLarge) => ApiError::new("catalog_full", "too many songs or folders"),
        CoreError::NotFound => ApiError::invalid("unknown folder"),
        other => other.into(),
    }
}

/// An error of the system as the interface may see it.
fn without_bookmark(e: ApiError, bookmark: &Bookmark) -> ApiError {
    if e.message.contains(bookmark.reveal()) { ApiError::new(e.code, "folder access failed") } else { e }
}

fn list_files(access: &impl FolderAccess, bookmark: &Bookmark) -> ApiResult<Vec<FolderSong>> {
    let files = access.list(bookmark.reveal()).map_err(|e| without_bookmark(e, bookmark))?;
    let song = |f: FolderFile| FolderSong { path: f.path, bytes: f.bytes, modified_unix: f.modified_unix };
    Ok(files.into_iter().map(song).collect())
}

/// Lets the user choose a folder and lists it. `reopen` is a folder of the
/// catalogue that is chosen again because its permission was lost. `None` if
/// the user gave up.
fn add_folder(
    ws: &Workspace,
    imports: &FolderImports,
    access: &impl FolderAccess,
    reopen: Option<&str>,
) -> ApiResult<Option<Scan>> {
    let Some(picked) = access.pick()? else { return Ok(None) };
    let bookmark = Bookmark::new(picked.bookmark);
    let files = list_files(access, &bookmark)?;
    let scan = imports.change(ws, |catalog| match reopen {
        Some(id) => {
            let changes = catalog.reopen_folder(ws, id, &picked.name, bookmark, files)?;
            Ok(Scan::of(catalog, id.to_owned(), changes))
        }
        None => {
            let (folder, changes) = catalog.add_folder(ws, &picked.name, bookmark, files)?;
            Ok(Scan::of(catalog, folder, changes))
        }
    })?;
    Ok(Some(scan))
}

/// What opens a folder now. A bookmark that is out of date still works, but
/// may stop doing so: it is replaced at every chance.
fn renewed(
    ws: &Workspace,
    imports: &FolderImports,
    access: &impl FolderAccess,
    id: &str,
    bookmark: Bookmark,
) -> Bookmark {
    // Whether the folder can be read is for the next step to say.
    let Ok(Some(folder)) = access.renew(bookmark.reveal()) else { return bookmark };
    let new = Bookmark::new(folder.bookmark);
    if let Err(e) = imports.change(ws, |catalog| catalog.renew_folder(id, &folder.name, new.clone())) {
        log::warn!("could not renew the access to a folder: {e}");
    }
    new
}

fn rescan(ws: &Workspace, imports: &FolderImports, access: &impl FolderAccess, id: &str) -> ApiResult<Scan> {
    let bookmark = {
        let _file = lock(&imports.file);
        let catalog = Catalog::load(ws)?;
        catalog.folder(id).ok_or_else(|| catalog_error(CoreError::NotFound))?.bookmark.clone()
    };
    let bookmark = renewed(ws, imports, access, id, bookmark);
    let files = list_files(access, &bookmark)?;
    imports.change(ws, |catalog| {
        let changes = catalog.rescan(ws, id, files)?;
        Ok(Scan::of(catalog, id.to_owned(), changes))
    })
}

/// Makes a song of a folder a song of the library and returns its id. One
/// that already is in the library is not copied, and one that turns out to be
/// after the copy is not imported again.
fn import_song(
    ws: &Workspace,
    imports: &FolderImports,
    access: &impl FolderAccess,
    folder: &str,
    path: &str,
    enqueue: impl FnOnce(PathBuf) -> bool,
) -> ApiResult<String> {
    let _running = imports.start(folder, path)?;
    let (file, bookmark) = {
        let _file = lock(&imports.file);
        let catalog = Catalog::load(ws)?;
        if let Some(id) = catalog.song_in_library(ws, folder, path) {
            return Ok(id);
        }
        let known = catalog.song(folder, path).zip(catalog.folder(folder));
        let (file, folder) = known.ok_or_else(|| ApiError::new("file_gone", "not in the catalogue"))?;
        (file.clone(), folder.bookmark.clone())
    };
    if file.bytes > ws.limits().max_file_bytes {
        return Err(CoreError::from(RejectReason::TooLarge).into()); // before a long download
    }

    let bookmark = renewed(ws, imports, access, folder, bookmark);

    // The copy is named after the title the user saw in the list, which the
    // song keeps if it has no tags.
    let extension = allowed_extension(Path::new(path))?;
    let title = title_of(path.rsplit('/').next().unwrap_or_default());
    let place = PendingCopy::new(ws, Path::new(&format!("{title}.{extension}")), &extension)?;
    access.copy(bookmark.reveal(), path, place.path()).map_err(|e| without_bookmark(e, &bookmark))?;
    if let Some(id) = find_imported(ws, place.path())? {
        imports.change(ws, |catalog| {
            catalog.note(Import::from_folder(&id, folder, &file));
            Ok(())
        })?;
        return Ok(id);
    }

    let copy = place.keep();
    let (done, song) = channel();
    lock(&imports.waiting).insert(copy.clone(), Waiting { folder: folder.to_owned(), file, done });
    if !enqueue(copy.clone()) {
        lock(&imports.waiting).remove(&copy);
        return Err(ApiError::new("internal", "could not queue the import"));
    }
    song.recv().map_err(|_| ApiError::new("internal", "the import stopped"))?
}

/// Called by the import worker after every import: notes which file became
/// which song, and tells whoever waits for it.
pub fn import_finished(state: &AppState, path: &Path, result: Result<&SongProject, &ApiError>) {
    if state.phone
        && let Ok(ws) = state.workspace()
    {
        finish(&ws, &state.catalog, path, result);
    }
}

fn finish(ws: &Workspace, imports: &FolderImports, path: &Path, result: Result<&SongProject, &ApiError>) {
    let waiting = lock(&imports.waiting).remove(path);
    if let Ok(song) = result {
        let import = match &waiting {
            Some(w) => Import::from_folder(&song.id, &w.folder, &w.file),
            None => Import::by_hand(&song.id, path, source_bytes(ws, song)),
        };
        // Without the note the next tap copies the song again, and finds it
        // in the library by its content.
        if let Err(e) = imports.change(ws, |catalog| {
            catalog.note(import);
            Ok(())
        }) {
            log::warn!("could not note an import in the catalogue: {e}");
        }
    }
    if let Some(w) = waiting {
        let _ = w.done.send(result.map(|song| song.id.clone()).map_err(Clone::clone));
    }
}

fn source_bytes(ws: &Workspace, song: &SongProject) -> u64 {
    let source = ws.song_dir(&song.id).map(|dir| dir.join(&song.source_file));
    source.ok().and_then(|path| std::fs::metadata(path).ok()).map_or(0, |m| m.len())
}

/// Runs a command that may block, in the phone app only.
async fn blocking<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&AppHandle, &AppState, &Workspace) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = phone_state(&app)?;
        work(&app, &state, &state.workspace()?)
    })
    .await
    .map_err(|_| ApiError::new("internal", "reading the folder crashed"))?
}

/// Lets the user choose a folder and lists its songs; `null` if they gave
/// up. With `reopen`, the choice replaces that folder of the catalogue.
#[tauri::command]
pub async fn add_catalog_folder(app: AppHandle, reopen: Option<String>) -> ApiResult<Option<Scan>> {
    blocking(app, move |app, state, ws| add_folder(ws, &state.catalog, app, reopen.as_deref())).await
}

/// The chosen folders and their songs, as they were at the last scan.
#[tauri::command]
pub async fn list_catalog(app: AppHandle) -> ApiResult<Vec<FolderListing>> {
    blocking(app, |_, state, ws| {
        let _file = lock(&state.catalog.file);
        Ok(Catalog::load(ws)?.list(ws))
    })
    .await
}

/// Reads a folder again.
#[tauri::command]
pub async fn rescan_catalog_folder(app: AppHandle, id: String) -> ApiResult<Scan> {
    blocking(app, move |app, state, ws| rescan(ws, &state.catalog, app, &id)).await
}

/// Forgets a folder. Its files and the songs imported from it stay.
#[tauri::command]
pub async fn remove_catalog_folder(app: AppHandle, id: String) -> ApiResult<()> {
    blocking(app, move |_, state, ws| state.catalog.change(ws, |catalog| catalog.remove_folder(&id))).await
}

/// Copies a song of a folder into the library and returns its id there.
#[tauri::command]
pub async fn import_catalog_song(app: AppHandle, folder: String, path: String) -> ApiResult<String> {
    blocking(app, move |app, state, ws| {
        let enqueue = |copy: PathBuf| state.jobs.enqueue(app, copy, None, Origin::Folder).is_some();
        import_song(ws, &state.catalog, app, &folder, &path, enqueue)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use joshua_core::StereoBuffer;
    use joshua_core::import::ImportOptions;
    use joshua_core::security::Limits;
    use joshua_core::separation::StemFormat;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    const SECRET: &str = "Ym9va21hcms=";
    const RENEWED: &str = "bmV3IG9uZQ==";

    /// Answers like the system, with a real folder.
    struct Phone {
        dir: PathBuf,
        gives_up: bool,
        /// What every call fails with, if anything.
        error: Option<&'static str>,
        /// The folder was renamed: its bookmark is out of date.
        moved: bool,
        copies: AtomicUsize,
    }

    impl Phone {
        fn check(&self) -> ApiResult<()> {
            self.error.map_or(Ok(()), |code| Err(ApiError::new(code, format!("cannot open {SECRET}"))))
        }
    }

    impl FolderAccess for Phone {
        fn pick(&self) -> ApiResult<Option<PickedFolder>> {
            Ok((!self.gives_up).then(|| PickedFolder { bookmark: SECRET.into(), name: "Band".into() }))
        }

        fn renew(&self, bookmark: &str) -> ApiResult<Option<PickedFolder>> {
            self.check()?;
            let stale = self.moved && bookmark == SECRET;
            Ok(stale.then(|| PickedFolder { bookmark: RENEWED.into(), name: "The Band".into() }))
        }

        fn list(&self, bookmark: &str) -> ApiResult<Vec<FolderFile>> {
            self.check()?;
            assert_eq!(bookmark, if self.moved { RENEWED } else { SECRET });
            let files = std::fs::read_dir(&self.dir).unwrap().flatten();
            let file = |e: std::fs::DirEntry| FolderFile {
                path: e.file_name().into_string().unwrap(),
                bytes: e.metadata().unwrap().len(),
                modified_unix: 1,
            };
            Ok(files.map(file).collect())
        }

        fn copy(&self, bookmark: &str, path: &str, to: &Path) -> ApiResult<()> {
            self.check()?;
            assert_eq!(bookmark, if self.moved { RENEWED } else { SECRET });
            self.copies.fetch_add(1, Ordering::Relaxed);
            std::fs::copy(self.dir.join(path), to).map_err(|_| ApiError::new("file_gone", "gone"))?;
            Ok(())
        }
    }

    struct Setup {
        _dir: tempfile::TempDir,
        ws: Workspace,
        imports: FolderImports,
        phone: Phone,
    }

    fn setup(songs: &[&str]) -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        let folder = dir.path().join("band");
        std::fs::create_dir(&folder).unwrap();
        for (i, name) in songs.iter().enumerate() {
            let tone = (0..8_000).map(|n| (n as f32 * 0.05 * (i + 1) as f32).sin() * 0.3).collect();
            let tone = StereoBuffer::from_mono(8_000, tone).unwrap();
            joshua_core::wav::write_stereo_wav(&folder.join(name), &tone).unwrap();
        }
        let phone = Phone { dir: folder, gives_up: false, error: None, moved: false, copies: AtomicUsize::new(0) };
        Setup { _dir: dir, ws, imports: FolderImports::default(), phone }
    }

    impl Setup {
        /// Does what the import worker does with a copy.
        fn work(&self, copy: &Path) {
            let opts = ImportOptions {
                separator: None,
                stem_format: StemFormat::Flac,
                folder: None,
                progress: &|_, _| {},
                cancel: &AtomicBool::new(false),
            };
            let result = joshua_core::import::import_song(&self.ws, copy, &opts).map_err(ApiError::from);
            finish(&self.ws, &self.imports, copy, result.as_ref());
        }

        fn tap(&self, folder: &str, path: &str) -> ApiResult<String> {
            import_song(&self.ws, &self.imports, &self.phone, folder, path, |copy| {
                self.work(&copy);
                true
            })
        }

        fn add(&self) -> Scan {
            add_folder(&self.ws, &self.imports, &self.phone, None).unwrap().unwrap()
        }

        fn listing(&self) -> FolderListing {
            Catalog::load(&self.ws).unwrap().list(&self.ws).remove(0)
        }

        fn copies(&self) -> usize {
            self.phone.copies.load(Ordering::Relaxed)
        }
    }

    #[test]
    fn a_song_is_copied_when_it_is_tapped_and_only_once() {
        let s = setup(&["01 Baião.wav", "02 Xote.wav"]);
        let scan = s.add();
        assert_eq!(scan.changes, Changes { added: 2, changed: 0, removed: 0 });
        assert_eq!((s.copies(), s.ws.list_songs().unwrap().len()), (0, 0), "listing copies nothing");

        let id = s.tap(&scan.folder, "01 Baião.wav").unwrap();
        assert_eq!(s.ws.load_project(&id).unwrap().title, "Baião", "the title of the list");
        assert_eq!(s.listing().songs[0].song_id.as_ref(), Some(&id));
        assert_eq!(s.listing().songs[1].song_id, None);

        assert_eq!(s.tap(&scan.folder, "01 Baião.wav").unwrap(), id);
        assert_eq!((s.copies(), s.ws.list_songs().unwrap().len()), (1, 1));
        assert!(s.phone.dir.join("01 Baião.wav").is_file(), "the user's file stays");
    }

    #[test]
    fn a_song_that_is_in_the_library_under_another_name_is_not_imported_again() {
        let s = setup(&["Baião.wav"]);
        // Picked by hand long ago, before the catalogue took notes.
        let copy = s.ws.root().join("Untitled 7.wav");
        std::fs::copy(s.phone.dir.join("Baião.wav"), &copy).unwrap();
        s.work(&copy);
        let id = s.ws.list_songs().unwrap()[0].id.clone();

        let folder = s.add().folder;
        assert_eq!(s.listing().songs[0].song_id, None);
        assert_eq!(s.tap(&folder, "Baião.wav").unwrap(), id);
        assert_eq!(s.ws.list_songs().unwrap().len(), 1);
        assert_eq!(s.listing().songs[0].song_id, Some(id));
        assert_eq!(std::fs::read_dir(s.ws.tmp_dir()).unwrap().count(), 0, "the copy is gone");
    }

    #[test]
    fn the_access_to_a_folder_that_was_renamed_is_renewed() {
        for (by, songs) in [("a tap", 1), ("a scan", 0)] {
            let mut s = setup(&["a.wav"]);
            let folder = s.add().folder;
            s.phone.moved = true;
            if songs == 1 {
                s.tap(&folder, "a.wav").unwrap();
            } else {
                rescan(&s.ws, &s.imports, &s.phone, &folder).unwrap();
            }
            let catalog = Catalog::load(&s.ws).unwrap();
            let known = catalog.folder(&folder).unwrap();
            assert_eq!((known.bookmark.reveal(), known.name.as_str()), (RENEWED, "The Band"), "{by}");
            assert_eq!(s.ws.list_songs().unwrap().len(), songs, "{by}");
        }
    }

    #[test]
    fn a_song_picked_by_hand_shows_as_imported() {
        let s = setup(&["Baião.wav"]);
        let copy = s.ws.root().join("Baião.wav");
        std::fs::copy(s.phone.dir.join("Baião.wav"), &copy).unwrap();
        s.work(&copy);
        s.add();
        assert!(s.listing().songs[0].song_id.is_some());
    }

    #[test]
    fn what_goes_wrong_is_told_apart_and_leaves_nothing_behind() {
        let mut s = setup(&["a.wav", "b.wav"]);
        std::fs::write(s.phone.dir.join("noise.mp3"), b"not audio at all").unwrap();
        let folder = s.add().folder;
        let code = |r: ApiResult<String>| r.unwrap_err().code;

        std::fs::remove_file(s.phone.dir.join("a.wav")).unwrap();
        assert_eq!(code(s.tap(&folder, "a.wav")), "file_gone");
        assert_eq!(code(s.tap(&folder, "noise.mp3")), "unrecognized_signature");
        for unknown in ["never listed.wav", "../ws/a.wav", "/etc/hosts", ""] {
            assert_eq!(code(s.tap(&folder, unknown)), "file_gone", "{unknown}");
        }
        assert_eq!(code(s.tap("no-such-folder", "b.wav")), "file_gone");
        for lost in ["folder_denied", "folder_offline"] {
            s.phone.error = Some(lost);
            for e in [
                s.tap(&folder, "b.wav").unwrap_err(),
                rescan(&s.ws, &s.imports, &s.phone, &folder).unwrap_err(),
                add_folder(&s.ws, &s.imports, &s.phone, None).unwrap_err(),
            ] {
                assert_eq!(e.code, lost);
                assert!(!e.message.contains(SECRET));
            }
        }
        assert_eq!(s.listing().songs.len(), 3, "a failed scan keeps the list");
        assert!(lock(&s.imports.running).is_empty() && lock(&s.imports.waiting).is_empty());
        assert_eq!(s.ws.list_songs().unwrap().len(), 0);
    }

    #[test]
    fn a_folder_can_be_scanned_chosen_again_and_removed() {
        let mut s = setup(&["a.wav"]);
        let folder = s.add().folder;
        let id = s.tap(&folder, "a.wav").unwrap();
        std::fs::copy(s.phone.dir.join("a.wav"), s.phone.dir.join("b.wav")).unwrap();
        let scan = rescan(&s.ws, &s.imports, &s.phone, &folder).unwrap();
        assert_eq!(scan.changes, Changes { added: 1, changed: 0, removed: 0 });
        let again = add_folder(&s.ws, &s.imports, &s.phone, Some(&folder)).unwrap().unwrap();
        assert_eq!(again, Scan { folder: folder.clone(), name: "Band".into(), changes: Changes::default() });

        s.phone.gives_up = true;
        assert_eq!(add_folder(&s.ws, &s.imports, &s.phone, None).unwrap(), None);
        s.imports.change(&s.ws, |c| c.remove_folder(&folder)).unwrap();
        assert!(Catalog::load(&s.ws).unwrap().list(&s.ws).is_empty());
        assert!(s.ws.load_project(&id).is_ok());
        assert_eq!(rescan(&s.ws, &s.imports, &s.phone, &folder).unwrap_err().code, "invalid_argument");
    }

    #[test]
    fn the_same_song_is_copied_once_at_a_time() {
        let imports = FolderImports::default();
        let first = imports.start("f", "a.mp3").unwrap();
        assert_eq!(imports.start("f", "a.mp3").err().unwrap().code, "catalog_busy");
        let others: Vec<_> = (1..MAX_COPIES).map(|n| imports.start("f", &n.to_string()).unwrap()).collect();
        assert_eq!(imports.start("f", "one more").err().unwrap().code, "catalog_busy");
        drop(others);
        drop(first);
        assert!(imports.start("f", "a.mp3").is_ok());
    }

    #[test]
    fn the_interface_gets_flat_numbers() {
        let changes = Changes { added: 1, changed: 2, removed: 3 };
        let json = serde_json::to_string(&Scan { folder: "f".into(), name: "Band".into(), changes }).unwrap();
        assert_eq!(json, r#"{"folder":"f","name":"Band","added":1,"changed":2,"removed":3}"#);
    }
}
