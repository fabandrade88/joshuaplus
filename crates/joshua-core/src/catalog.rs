//! Songs in folders of other apps that the user let the phone app read
//! (Files, iCloud Drive and other providers).
//!
//! The catalogue only remembers what a folder holds: names, sizes and dates.
//! A song is copied into the library when the user opens or separates it, and
//! nothing in the user's folder is ever changed or deleted. It is stored in
//! `<workspace>/.joshua/catalog.json`.
//!
//! ## Which songs are already in the library
//! Reading the files would download the ones that are only in the cloud, so
//! the catalogue notes what it knows of every imported file instead: the
//! folder and path it came from, its name, its size and its date. A file is in
//! the library if it has the place and size of a note, or its name, size and
//! date (a file that was moved, or a folder that was removed and added again).
//! The note points to the id of the song, so its title can change. A file
//! nobody made a note of is compared with the library once it is copied
//! ([`find_imported`]), before it becomes a second song.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, RejectReason, Result};
use crate::folders::clean_name;
use crate::import::copy_name;
use crate::project::PROJECT_FILE;
use crate::security::{
    allowed_extension, atomic_write, is_valid_song_id, open_regular, random_suffix, resolve_within, sanitize_title,
};
use crate::workspace::{PRIVATE_DIR, Workspace};

pub const CATALOG_FILE: &str = "catalog.json";
/// Most folders in the catalogue.
pub const MAX_FOLDERS: usize = 20;
/// Most songs in all folders together.
pub const MAX_SONGS: usize = 20_000;
const VERSION: u32 = 1;
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PATH_BYTES: usize = 1024;
const MAX_BOOKMARK_BYTES: usize = 64 * 1024;
const MAX_NAME_CHARS: usize = 60;

/// What opens a folder again after a restart. Whoever has it can ask the
/// system for the folder, so it stays out of the log and of the interface.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Bookmark(String);

impl Bookmark {
    #[must_use]
    pub const fn new(raw: String) -> Self {
        Self(raw)
    }

    /// The bookmark itself, for the system and nobody else.
    #[must_use]
    pub fn reveal(&self) -> &str {
        &self.0
    }

    fn is_valid(&self) -> bool {
        (1..=MAX_BOOKMARK_BYTES).contains(&self.0.len()) && !self.0.chars().any(char::is_control)
    }
}

impl std::fmt::Debug for Bookmark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Bookmark(hidden)")
    }
}

/// A song in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderSong {
    /// Path inside the folder, with `/` between its parts, as the system
    /// wrote it: it finds the file again, and is not for display.
    pub path: String,
    /// Zero if the provider does not know it.
    pub bytes: u64,
    pub modified_unix: u64,
}

/// A folder and what it held when it was last read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogFolder {
    pub id: String,
    pub name: String,
    pub bookmark: Bookmark,
    /// Sorted by path, each path once.
    songs: Vec<FolderSong>,
}

/// Where in the catalogue a file is, or was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    folder: String,
    path: String,
}

/// What is known of a file that became a song of the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Import {
    /// Id of the song.
    song: String,
    /// File name as [`copy_name`] writes it.
    name: String,
    bytes: u64,
    /// Not known for a song picked by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modified_unix: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<Place>,
}

impl Import {
    /// A song of a folder of the catalogue.
    #[must_use]
    pub fn from_folder(song_id: &str, folder: &str, file: &FolderSong) -> Self {
        Self {
            song: song_id.to_owned(),
            name: file_key(&file.path),
            bytes: file.bytes,
            modified_unix: Some(file.modified_unix),
            place: Some(Place { folder: folder.to_owned(), path: file.path.clone() }),
        }
    }

    /// A file the user picked by hand.
    #[must_use]
    pub fn by_hand(song_id: &str, file: &Path, bytes: u64) -> Self {
        let name = file_key(&file.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
        Self { song: song_id.to_owned(), name, bytes, modified_unix: None, place: None }
    }

    fn is_valid(&self) -> bool {
        is_valid_song_id(&self.song)
            && self.name.len() <= MAX_PATH_BYTES
            && self.place.as_ref().is_none_or(|p| is_valid_song_id(&p.folder) && is_song_path(&p.path))
    }
}

/// What reading a folder again found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Changes {
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
}

/// A folder as the interface shows it: no bookmark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FolderListing {
    pub id: String,
    pub name: String,
    pub songs: Vec<ListedSong>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedSong {
    /// Names the song in a command. Not for display.
    pub path: String,
    pub title: String,
    /// Folders between the chosen folder and the song.
    pub within: Option<String>,
    pub bytes: u64,
    /// The song of the library that this file became.
    pub song_id: Option<String>,
    /// The library has an earlier version of this file.
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    version: u32,
    folders: Vec<CatalogFolder>,
    imports: Vec<Import>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self { version: VERSION, folders: Vec::new(), imports: Vec::new() }
    }
}

impl Catalog {
    /// Reads the catalogue. It can be made again by choosing the folders, so
    /// a damaged or manipulated one counts as empty.
    ///
    /// # Errors
    /// The file exists but cannot be read now: treating it as empty would
    /// lose it with the next change.
    pub fn load(ws: &Workspace) -> Result<Self> {
        let file = match open_regular(&ws.root().join(PRIVATE_DIR).join(CATALOG_FILE)) {
            Ok(file) => file,
            Err(CoreError::Io(e)) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            Err(_) => return Ok(Self::default()),
        };
        let mut json = Vec::new();
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut json)?;
        if json.len() as u64 > MAX_FILE_BYTES {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&json).ok().filter(Self::is_valid).unwrap_or_default())
    }

    /// Writes the catalogue, without the notes on songs that are no longer
    /// in the library.
    ///
    /// # Errors
    /// [`RejectReason::TooLarge`] if it would not be read again; I/O errors.
    pub fn save(&mut self, ws: &Workspace) -> Result<()> {
        self.imports.retain(|i| in_library(ws, &i.song));
        self.imports.drain(..self.imports.len().saturating_sub(MAX_SONGS));
        if !self.is_valid() {
            return Err(RejectReason::InvalidProject.into());
        }
        let json = serde_json::to_vec(self).map_err(|e| CoreError::Project(e.to_string()))?;
        if json.len() as u64 > MAX_FILE_BYTES {
            return Err(RejectReason::TooLarge.into());
        }
        atomic_write(&ws.root().join(PRIVATE_DIR), CATALOG_FILE, &json, true)
    }

    fn is_valid(&self) -> bool {
        let ids: HashSet<&str> = self.folders.iter().map(|f| f.id.as_str()).collect();
        self.version == VERSION
            && self.folders.len() <= MAX_FOLDERS
            && ids.len() == self.folders.len()
            && self.folders.iter().map(|f| f.songs.len()).sum::<usize>() <= MAX_SONGS
            && self.imports.len() <= MAX_SONGS
            && self.imports.iter().all(Import::is_valid)
            && self.folders.iter().all(|f| {
                is_valid_song_id(&f.id)
                    && clean_name(&f.name).is_ok_and(|name| name == f.name)
                    && f.bookmark.is_valid()
                    && f.songs.iter().all(|s| is_song_path(&s.path))
                    && f.songs.windows(2).all(|pair| pair[0].path < pair[1].path)
            })
    }

    #[must_use]
    pub fn folder(&self, id: &str) -> Option<&CatalogFolder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// A song of a folder by its path. The interface can only name files
    /// that the system listed.
    #[must_use]
    pub fn song(&self, folder: &str, path: &str) -> Option<&FolderSong> {
        let songs = &self.folder(folder)?.songs;
        songs.binary_search_by(|s| s.path.as_str().cmp(path)).ok().map(|i| &songs[i])
    }

    /// Adds a folder the user chose, with the files the system found in it.
    /// If it is already there, it is read again instead: the bookmark does
    /// not tell, but its name and content do.
    ///
    /// # Errors
    /// See [`rescan`](Self::rescan).
    pub fn add_folder(
        &mut self,
        ws: &Workspace,
        name: &str,
        bookmark: Bookmark,
        files: Vec<FolderSong>,
    ) -> Result<(String, Changes)> {
        let name = folder_name(name);
        let songs = songs_of(ws, files)?;
        if let Some(known) = self.folders.iter().find(|f| f.name == name && mostly_same(&f.songs, &songs)) {
            let id = known.id.clone();
            let changes = self.reopen_folder(ws, &id, &name, bookmark, songs)?;
            return Ok((id, changes));
        }
        self.check_room(None, songs.len())?;
        let changes = Changes { added: songs.len(), ..Changes::default() };
        let id = random_suffix();
        self.folders.push(CatalogFolder { id: id.clone(), name, bookmark, songs });
        Ok((id, changes))
    }

    /// Replaces the list of a folder with what the system finds in it now.
    /// Songs of the library stay as they are.
    ///
    /// # Errors
    /// [`CoreError::NotFound`] for an unknown folder,
    /// [`RejectReason::TooLarge`] for more songs than the catalogue holds,
    /// [`RejectReason::NestedWorkspace`] if the folder holds the app's own
    /// library.
    pub fn rescan(&mut self, ws: &Workspace, id: &str, files: Vec<FolderSong>) -> Result<Changes> {
        let songs = songs_of(ws, files)?;
        self.check_room(Some(id), songs.len())?;
        let folder = self.folders.iter_mut().find(|f| f.id == id).ok_or(CoreError::NotFound)?;
        let changes = changes(&folder.songs, &songs);
        folder.songs = songs;
        Ok(changes)
    }

    /// The user chose a folder again whose permission was lost.
    ///
    /// # Errors
    /// See [`rescan`](Self::rescan).
    pub fn reopen_folder(
        &mut self,
        ws: &Workspace,
        id: &str,
        name: &str,
        bookmark: Bookmark,
        files: Vec<FolderSong>,
    ) -> Result<Changes> {
        let changes = self.rescan(ws, id, files)?;
        self.renew_folder(id, name, bookmark)?;
        Ok(changes)
    }

    /// Notes how the system finds a folder from now on, and what it is called.
    ///
    /// # Errors
    /// [`CoreError::NotFound`] for an unknown folder.
    pub fn renew_folder(&mut self, id: &str, name: &str, bookmark: Bookmark) -> Result<()> {
        let folder = self.folders.iter_mut().find(|f| f.id == id).ok_or(CoreError::NotFound)?;
        folder.name = folder_name(name);
        folder.bookmark = bookmark;
        Ok(())
    }

    /// Forgets a folder and its list. Its songs in the library stay, and
    /// are recognised if the folder is added again.
    ///
    /// # Errors
    /// [`CoreError::NotFound`] for an unknown folder.
    pub fn remove_folder(&mut self, id: &str) -> Result<()> {
        let before = self.folders.len();
        self.folders.retain(|f| f.id != id);
        if self.folders.len() == before {
            return Err(CoreError::NotFound);
        }
        for import in &mut self.imports {
            import.place.take_if(|p| p.folder == id);
        }
        Ok(())
    }

    /// Notes that a file became a song of the library.
    pub fn note(&mut self, mut import: Import) {
        // The folder may have been removed while its song was copied.
        import.place.take_if(|p| !self.folders.iter().any(|f| f.id == p.folder));
        if import.place.is_some() {
            for earlier in self.imports.iter_mut().filter(|i| i.place == import.place) {
                earlier.place = None;
            }
        }
        self.imports.push(import);
    }

    /// The folders as the interface shows them.
    #[must_use]
    pub fn list(&self, ws: &Workspace) -> Vec<FolderListing> {
        let known = KnownImports::new(&self.imports, ws);
        self.folders.iter().map(|f| known.list(f)).collect()
    }

    /// The song of the library that a file became, if there is one.
    #[must_use]
    pub fn song_in_library(&self, ws: &Workspace, folder: &str, path: &str) -> Option<String> {
        let songs = KnownImports::new(&self.imports, ws).list(self.folder(folder)?).songs;
        songs.into_iter().find(|s| s.path == path)?.song_id
    }

    fn check_room(&self, replacing: Option<&str>, songs: usize) -> Result<()> {
        let others = || self.folders.iter().filter(|f| Some(f.id.as_str()) != replacing);
        let total = others().map(|f| f.songs.len()).sum::<usize>().saturating_add(songs);
        if others().count() < MAX_FOLDERS && total <= MAX_SONGS { Ok(()) } else { Err(RejectReason::TooLarge.into()) }
    }
}

/// The notes on songs that are still in the library, by what recognises them.
struct KnownImports<'a> {
    by_place: HashMap<(&'a str, &'a str), &'a Import>,
    by_name: HashMap<(&'a str, u64), Vec<&'a Import>>,
}

impl<'a> KnownImports<'a> {
    fn new(imports: &'a [Import], ws: &Workspace) -> Self {
        let mut known = Self { by_place: HashMap::new(), by_name: HashMap::new() };
        for import in imports.iter().filter(|i| in_library(ws, &i.song)) {
            if let Some(place) = &import.place {
                known.by_place.insert((&place.folder, &place.path), import);
            }
            // Without a size, the name alone would prove too little.
            if import.bytes > 0 {
                known.by_name.entry((&import.name, import.bytes)).or_default().push(import);
            }
        }
        known
    }

    fn list(&self, folder: &CatalogFolder) -> FolderListing {
        let keys: Vec<String> = folder.songs.iter().map(|s| file_key(&s.path)).collect();
        let mut alike: HashMap<(&str, u64), usize> = HashMap::new();
        for (key, song) in keys.iter().zip(&folder.songs) {
            *alike.entry((key, song.bytes)).or_default() += 1;
        }
        let songs = folder.songs.iter().zip(&keys).map(|(file, key)| {
            let here = self.by_place.get(&(folder.id.as_str(), file.path.as_str()));
            // Some providers only know the size once the file is downloaded.
            let same = here.filter(|i| i.bytes == file.bytes || i.bytes == 0 || file.bytes == 0);
            let alone = alike.get(&(key.as_str(), file.bytes)) == Some(&1);
            let import = same.copied().or_else(|| self.elsewhere(key, file, alone));
            let (within, name) = file.path.rsplit_once('/').map_or((None, file.path.as_str()), |(w, n)| (Some(w), n));
            ListedSong {
                path: file.path.clone(),
                title: title_of(name),
                within: within.map(sanitize_title),
                bytes: file.bytes,
                song_id: import.map(|i| i.song.clone()),
                changed: import.is_none() && here.is_some(),
            }
        });
        FolderListing { id: folder.id.clone(), name: folder.name.clone(), songs: songs.collect() }
    }

    /// The import of a file that was somewhere else: same name, size and
    /// date. A song picked by hand has no date, so it only counts for a file
    /// that is `alone` with its name and size in the folder.
    fn elsewhere(&self, key: &str, file: &FolderSong, alone: bool) -> Option<&'a Import> {
        let candidates = self.by_name.get(&(key, file.bytes))?;
        candidates.iter().copied().find(|i| i.modified_unix.map_or(alone, |date| date == file.modified_unix))
    }
}

/// The song of the library that was imported from a file with the same
/// content as `copy`. Only files of the same size are read.
///
/// # Errors
/// `copy` is not an audio file by its name, or cannot be read.
pub fn find_imported(ws: &Workspace, copy: &Path) -> Result<Option<String>> {
    let source = format!("source.{}", allowed_extension(copy)?);
    let bytes = open_regular(copy)?.metadata()?.len();
    for entry in std::fs::read_dir(ws.songs_dir())?.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().filter(|n| is_valid_song_id(n)) else { continue };
        let Ok(imported) = ws.song_dir(id).and_then(|dir| open_regular(&resolve_within(&dir, &source)?)) else {
            continue;
        };
        if imported.metadata().is_ok_and(|m| m.len() == bytes)
            && same_content(imported, open_regular(copy)?)?
            && ws.load_project(id).is_ok()
        {
            return Ok(Some(id.to_owned()));
        }
    }
    Ok(None)
}

fn same_content(mut a: File, mut b: File) -> Result<bool> {
    const CHUNK: u64 = 256 * 1024;
    let (mut from_a, mut from_b) = (Vec::new(), Vec::new());
    loop {
        from_a.clear();
        from_b.clear();
        a.by_ref().take(CHUNK).read_to_end(&mut from_a)?;
        b.by_ref().take(CHUNK).read_to_end(&mut from_b)?;
        if from_a != from_b {
            return Ok(false);
        }
        if from_a.is_empty() {
            return Ok(true);
        }
    }
}

fn in_library(ws: &Workspace, id: &str) -> bool {
    ws.song_dir(id).is_ok_and(|dir| dir.join(PROJECT_FILE).is_file())
}

/// Whether `path` names a visible audio file inside a folder: relative, no
/// `..`, nothing that changes its meaning on another system.
fn is_song_path(path: &str) -> bool {
    path.len() <= MAX_PATH_BYTES
        && !path.chars().any(|c| c.is_control() || c == '\\')
        && path.split('/').all(|part| !part.is_empty() && !part.starts_with('.'))
        && allowed_extension(Path::new(path)).is_ok()
}

/// The songs among the files the system found, as the catalogue keeps them.
fn songs_of(ws: &Workspace, files: Vec<FolderSong>) -> Result<Vec<FolderSong>> {
    let mut songs: Vec<FolderSong> = files.into_iter().filter(|f| is_song_path(&f.path)).collect();
    // The iPhone's picker offers the app's own folder too.
    let owners: HashSet<&str> = songs.iter().filter_map(|s| song_dir_of(&s.path)).collect();
    if owners.into_iter().any(|id| in_library(ws, id)) {
        return Err(RejectReason::NestedWorkspace.into());
    }
    songs.sort_by(|a, b| a.path.cmp(&b.path));
    songs.dedup_by(|a, b| a.path == b.path);
    Ok(songs)
}

/// The song id in `…/<song id>/source.mp3` or `…/<song id>/stems/bass.flac`,
/// if `path` is a file of a library.
fn song_dir_of(path: &str) -> Option<&str> {
    let mut parts = path.rsplit('/');
    if parts.next()?.starts_with("source.") { parts.next() } else { parts.nth(1) }
}

/// Whether two lists are of the same folder: at least half of the shorter
/// one is also in the other, unchanged.
fn mostly_same(a: &[FolderSong], b: &[FolderSong]) -> bool {
    let known: HashSet<(&str, u64, u64)> = a.iter().map(|s| (s.path.as_str(), s.bytes, s.modified_unix)).collect();
    let shared = b.iter().filter(|s| known.contains(&(s.path.as_str(), s.bytes, s.modified_unix))).count();
    shared > 0 && shared * 2 >= a.len().min(b.len())
}

fn changes(before: &[FolderSong], now: &[FolderSong]) -> Changes {
    let known: HashMap<&str, &FolderSong> = before.iter().map(|s| (s.path.as_str(), s)).collect();
    let mut changes = Changes::default();
    for song in now {
        match known.get(song.path.as_str()) {
            None => changes.added += 1,
            Some(before) if *before != song => changes.changed += 1,
            Some(_) => {}
        }
    }
    changes.removed = (before.len() + changes.added).saturating_sub(now.len());
    changes
}

fn folder_name(raw: &str) -> String {
    let name: String = sanitize_title(raw).chars().take(MAX_NAME_CHARS).collect();
    name.trim().to_owned()
}

/// What two copies of the same file have in common, whatever happened to
/// their names on the way into the library.
fn file_key(path: &str) -> String {
    let name = Path::new(path.rsplit('/').next().unwrap_or_default());
    copy_name(name, &allowed_extension(name).unwrap_or_default())
}

/// A readable title from a file name: no extension, no track number, spaces
/// instead of underscores. The tags are read when the song is imported.
#[must_use]
pub fn title_of(file_name: &str) -> String {
    let stem = Path::new(file_name).file_stem().map(|s| s.to_string_lossy()).unwrap_or_default();
    let spaced = if stem.contains(char::is_whitespace) { stem.into_owned() } else { stem.replace('_', " ") };
    let clean = sanitize_title(&spaced);
    let title = without_track_number(&clean);
    if title.chars().any(char::is_alphanumeric) { title.to_owned() } else { clean }
}

/// Removes the track number of `01 Song`, `07. Song`, `7 - Song` and
/// `1-07 Song`. A bare number stays: it may be the title ("99 Luftballons").
fn without_track_number(name: &str) -> &str {
    let after_digits = name.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = &name[..name.len() - after_digits.len()];
    let rest = after_digits.trim_start();
    if !(1..=3).contains(&digits.len()) || rest.is_empty() {
        return name;
    }
    if let Some(marked) = rest.strip_prefix(['.', ')', '-']) {
        let track = marked.trim_start_matches(|c: char| c.is_ascii_digit());
        // `1-07 Song`: disc and track.
        let disc = rest.len() == after_digits.len() && rest.starts_with('-') && marked.len() - track.len() == 2;
        let title = if disc { track } else { marked };
        return if title.starts_with(char::is_whitespace) { title.trim_start() } else { name };
    }
    let zero = digits.len() == 2 && digits.starts_with('0');
    if zero && rest.len() < after_digits.len() { rest } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::sample_project;
    use crate::security::Limits;
    use proptest::prelude::*;

    fn workspace() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(&dir.path().join("ws"), Limits::default()).unwrap();
        (dir, ws)
    }

    fn file(path: &str, bytes: u64, modified_unix: u64) -> FolderSong {
        FolderSong { path: path.into(), bytes, modified_unix }
    }

    fn bookmark(raw: &str) -> Bookmark {
        Bookmark::new(raw.into())
    }

    /// Puts a song with this source file into the library.
    fn library_song(ws: &Workspace, id: &str, source: &[u8]) {
        let dir = ws.song_dir(id).unwrap();
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("source.mp3"), source).unwrap();
        let project =
            crate::project::SongProject { id: id.into(), source_file: "source.mp3".into(), ..sample_project() };
        project.save(&dir).unwrap();
    }

    fn catalog_file(ws: &Workspace) -> std::path::PathBuf {
        ws.root().join(PRIVATE_DIR).join(CATALOG_FILE)
    }

    /// Song ids of a folder by path, as the interface sees them.
    fn recognised(catalog: &Catalog, ws: &Workspace, folder: usize) -> Vec<(String, Option<String>)> {
        catalog.list(ws)[folder].songs.iter().map(|s| (s.path.clone(), s.song_id.clone())).collect()
    }

    #[test]
    fn a_folder_is_listed_without_its_bookmark() {
        let (_dir, ws) = workspace();
        let mut catalog = Catalog::load(&ws).unwrap();
        let files = vec![file("Disc 1/02 Two.flac", 20, 2), file("One.mp3", 10, 1), file("cover.jpg", 5, 1)];
        let (id, changes) = catalog.add_folder(&ws, " My\u{202E} Songs ", bookmark("c2VjcmV0"), files).unwrap();
        catalog.save(&ws).unwrap();
        assert_eq!(changes, Changes { added: 2, changed: 0, removed: 0 });

        let catalog = Catalog::load(&ws).unwrap();
        let list = catalog.list(&ws);
        assert_eq!((list[0].id.as_str(), list[0].name.as_str()), (id.as_str(), "My Songs"));
        let titles: Vec<_> = list[0].songs.iter().map(|s| (s.title.as_str(), s.within.as_deref())).collect();
        assert_eq!(titles, [("Two", Some("Disc 1")), ("One", None)]);

        assert_eq!(catalog.folder(&id).unwrap().bookmark.reveal(), "c2VjcmV0");
        assert!(!serde_json::to_string(&list).unwrap().contains("c2VjcmV0"));
        assert!(!format!("{catalog:?}").contains("c2VjcmV0"), "a log line must not show it");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, ws) = workspace();
        Catalog::default().save(&ws).unwrap();
        assert_eq!(std::fs::metadata(catalog_file(&ws)).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn hostile_file_names_are_left_out() {
        let (_dir, ws) = workspace();
        let long = format!("{}.mp3", "a".repeat(2_000));
        let hostile = [
            "",
            "/",
            "/etc/passwd.mp3",
            "../up.mp3",
            "a/../../up.mp3",
            "a//b.mp3",
            "a/./b.mp3",
            "./a.mp3",
            "a/",
            ".hidden.mp3",
            ".Trash/a.mp3",
            "a\\b.mp3",
            "a\0.mp3",
            "a\nb.mp3",
            "\u{85}.mp3",
            "song.exe",
            "song",
            ".mp3",
            long.as_str(),
        ];
        let odd = [
            "日本語/夜に駆ける.mp3",
            "Ação\u{202E}3pm.mp3",
            "🎸.flac",
            "e\u{301}.mp3",
            "é.mp3",
            "AC:DC - T.N.T..mp3",
            "\u{200B}.mp3",
            "...and Justice.mp3",
            "a/... b.mp3",
        ];
        let files = hostile.iter().chain(&odd).map(|p| file(p, 1, 1)).collect();
        let mut catalog = Catalog::default();
        let (id, _) = catalog.add_folder(&ws, "", bookmark("b"), files).unwrap();
        catalog.save(&ws).unwrap();
        assert_eq!(Catalog::load(&ws).unwrap(), catalog);
        for path in hostile {
            assert!(catalog.song(&id, path).is_none(), "{path:?}");
        }
        // Names that start with a dot are hidden files on every phone.
        for path in &odd[..7] {
            assert_eq!(catalog.song(&id, path).unwrap().path, *path, "kept exactly as the system wrote it");
        }
        for song in &catalog.list(&ws)[0].songs {
            assert!(!song.title.is_empty() && !song.title.contains(['\u{202E}', '\u{200B}']), "{song:?}");
        }
        assert_eq!(catalog.list(&ws)[0].name, "Untitled");
    }

    #[test]
    fn a_damaged_or_manipulated_file_is_an_empty_catalogue() {
        let (_dir, ws) = workspace();
        let folder = |id: &str, name: &str, bookmark: &str, songs: &str| {
            format!(
                r#"{{"version":1,"imports":[],"folders":[{{"id":"{id}","name":"{name}","bookmark":"{bookmark}","songs":[{songs}]}}]}}"#
            )
        };
        let song = |path: &str| format!(r#"{{"path":"{path}","bytes":1,"modifiedUnix":1}}"#);
        std::fs::write(catalog_file(&ws), folder("a", "Band", "b", &song("a.mp3"))).unwrap();
        assert_eq!(Catalog::load(&ws).unwrap().folders.len(), 1, "the template itself is fine");

        let twice = format!("{0},{0}", song("a.mp3"));
        let too_many = vec![song("a.mp3"); MAX_SONGS + 1].join(",");
        for bad in [
            String::new(),
            "{".into(),
            "[]".into(),
            "[".repeat(100_000),
            r#"{"version":2,"folders":[],"imports":[]}"#.into(),
            r#"{"version":1,"folders":[],"imports":[],"more":1}"#.into(),
            r#"{"version":1,"folders":[],"imports":[{"song":"../x","name":"a.mp3","bytes":1}]}"#.into(),
            folder("../a", "Band", "b", ""),
            folder("a", "", "b", ""),
            folder("a", "Ba\u{202E}nd", "b", ""),
            folder("a", "Band", "", ""),
            folder("a", "Band", &"b".repeat(MAX_BOOKMARK_BYTES + 1), ""),
            folder("a", "Band", "b", &song("../a.mp3")),
            folder("a", "Band", "b", &song("/a.mp3")),
            folder("a", "Band", "b", &twice),
            folder("a", "Band", "b", r#"{"path":"a.mp3","bytes":-1,"modifiedUnix":1}"#),
            folder("a", "Band", "b", &too_many),
            " ".repeat(MAX_FILE_BYTES as usize + 1),
        ] {
            std::fs::write(catalog_file(&ws), &bad).unwrap();
            assert_eq!(Catalog::load(&ws).unwrap(), Catalog::default(), "{}", &bad[..bad.len().min(120)]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_its_place_is_not_followed() {
        let (dir, ws) = workspace();
        let outside = dir.path().join("outside.json");
        std::fs::write(&outside, r#"{"version":1,"folders":[],"imports":[]}"#).unwrap();
        std::os::unix::fs::symlink(&outside, catalog_file(&ws)).unwrap();
        assert_eq!(Catalog::load(&ws).unwrap(), Catalog::default());
        let mut catalog = Catalog::default();
        catalog.add_folder(&ws, "Band", bookmark("b"), vec![]).unwrap();
        catalog.save(&ws).unwrap();
        assert!(!std::fs::read_to_string(&outside).unwrap().contains("Band"));
        assert_eq!(Catalog::load(&ws).unwrap(), catalog);
    }

    #[test]
    fn a_scan_finds_added_changed_and_removed_files() {
        let (_dir, ws) = workspace();
        let mut catalog = Catalog::default();
        let before = vec![file("a.mp3", 1, 1), file("b.mp3", 2, 1), file("c.mp3", 3, 1)];
        let (id, _) = catalog.add_folder(&ws, "Band", bookmark("b"), before.clone()).unwrap();
        assert_eq!(catalog.rescan(&ws, &id, before).unwrap(), Changes::default());
        let now = vec![file("d.mp3", 4, 1), file("c.mp3", 3, 1), file("b.mp3", 9, 5), file("b.mp3", 9, 5)];
        assert_eq!(catalog.rescan(&ws, &id, now).unwrap(), Changes { added: 1, changed: 1, removed: 1 });
        assert_eq!(catalog.list(&ws)[0].songs.len(), 3, "a file listed twice is one song");
        assert!(matches!(catalog.rescan(&ws, "other", vec![]), Err(CoreError::NotFound)));
    }

    #[test]
    fn an_imported_song_is_recognised() {
        let (_dir, ws) = workspace();
        library_song(&ws, "tune-1", b"one");
        let mut catalog = Catalog::default();
        let files = vec![file("a/01 Tune.mp3", 3, 7), file("b.mp3", 3, 7)];
        let (id, _) = catalog.add_folder(&ws, "Band", bookmark("b"), files).unwrap();
        catalog.note(Import::from_folder("tune-1", &id, &file("a/01 Tune.mp3", 3, 7)));
        catalog.save(&ws).unwrap();
        let mut catalog = Catalog::load(&ws).unwrap();
        let imported = Some("tune-1".to_owned());
        assert_eq!(catalog.song_in_library(&ws, &id, "a/01 Tune.mp3"), imported);
        assert_eq!(catalog.song_in_library(&ws, &id, "b.mp3"), None);

        // Another title does not matter, nor the user's own folder it is in.
        let project = crate::project::SongProject { title: "Mine".into(), ..ws.load_project("tune-1").unwrap() };
        ws.save_project(&project).unwrap();
        let list = ws.create_folder("Sunday", "amber").unwrap();
        ws.move_song("tune-1", Some(&list.id)).unwrap();
        assert_eq!(catalog.song_in_library(&ws, &id, "a/01 Tune.mp3"), imported);

        // Nor does moving the file, or a new date with the same size.
        catalog.rescan(&ws, &id, vec![file("moved/01 Tune.mp3", 3, 7)]).unwrap();
        assert_eq!(catalog.song_in_library(&ws, &id, "moved/01 Tune.mp3"), imported);
        catalog.rescan(&ws, &id, vec![file("a/01 Tune.mp3", 3, 99)]).unwrap();
        assert_eq!(catalog.song_in_library(&ws, &id, "a/01 Tune.mp3"), imported);

        // A new version can be imported.
        catalog.rescan(&ws, &id, vec![file("a/01 Tune.mp3", 4, 99)]).unwrap();
        let song = catalog.list(&ws)[0].songs[0].clone();
        assert_eq!((song.song_id, song.changed), (None, true));
        library_song(&ws, "tune-2", b"four");
        catalog.note(Import::from_folder("tune-2", &id, &file("a/01 Tune.mp3", 4, 99)));
        assert_eq!(catalog.song_in_library(&ws, &id, "a/01 Tune.mp3").as_deref(), Some("tune-2"));

        // A deleted song can be imported again.
        ws.delete_song("tune-2").unwrap();
        assert_eq!(catalog.song_in_library(&ws, &id, "a/01 Tune.mp3"), None);
    }

    #[test]
    fn a_removed_folder_is_forgotten_but_its_songs_are_recognised_later() {
        let (_dir, ws) = workspace();
        library_song(&ws, "tune-1", b"one");
        let mut catalog = Catalog::default();
        let files = vec![file("secret name/a.mp3", 3, 7), file("secret name/b.mp3", 3, 7)];
        let (id, _) = catalog.add_folder(&ws, "Band", bookmark("b"), files.clone()).unwrap();
        catalog.note(Import::from_folder("tune-1", &id, &files[0]));
        catalog.remove_folder(&id).unwrap();
        assert!(matches!(catalog.remove_folder(&id), Err(CoreError::NotFound)));
        catalog.save(&ws).unwrap();
        assert!(!std::fs::read_to_string(catalog_file(&ws)).unwrap().contains("secret name"));
        assert!(ws.load_project("tune-1").is_ok());

        let mut catalog = Catalog::load(&ws).unwrap();
        catalog.add_folder(&ws, "Band", bookmark("new"), files).unwrap();
        let songs = recognised(&catalog, &ws, 0);
        assert_eq!(songs, [("secret name/a.mp3".into(), Some("tune-1".into())), ("secret name/b.mp3".into(), None)]);
    }

    #[test]
    fn a_song_picked_by_hand_is_recognised_if_there_is_no_doubt() {
        let (_dir, ws) = workspace();
        library_song(&ws, "mix-1", b"mix");
        let mut catalog = Catalog::default();
        catalog.note(Import::by_hand("mix-1", Path::new("/tmp/picked-1/AC-DC mix.mp3"), 3));
        let files = vec![file("AC:DC mix.MP3", 3, 1), file("other.mp3", 3, 1), file("x/AC:DC mix.mp3", 8, 1)];
        catalog.add_folder(&ws, "One", bookmark("b"), files).unwrap();
        assert_eq!(catalog.list(&ws)[0].songs.iter().filter(|s| s.song_id.is_some()).count(), 1);
        // Two files with that name and size: it could be either.
        let files = vec![file("a/AC:DC mix.mp3", 3, 1), file("b/AC:DC mix.mp3", 3, 2)];
        catalog.add_folder(&ws, "Two", bookmark("b"), files).unwrap();
        assert!(catalog.list(&ws)[1].songs.iter().all(|s| s.song_id.is_none()));
    }

    #[test]
    fn a_copy_of_a_song_in_the_library_is_found_by_its_content() {
        let (dir, ws) = workspace();
        library_song(&ws, "one-1", b"same length A");
        library_song(&ws, "two-2", b"same length B");
        let copy = dir.path().join("whatever.mp3");
        std::fs::write(&copy, b"same length B").unwrap();
        assert_eq!(find_imported(&ws, &copy).unwrap().as_deref(), Some("two-2"));
        std::fs::write(&copy, b"same length C").unwrap();
        assert_eq!(find_imported(&ws, &copy).unwrap(), None);
        assert!(find_imported(&ws, &dir.path().join("gone.mp3")).is_err());
    }

    #[test]
    fn the_same_folder_is_not_added_twice() {
        let (_dir, ws) = workspace();
        let mut catalog = Catalog::default();
        let files = vec![file("a.mp3", 1, 1), file("b.mp3", 2, 1)];
        let (id, _) = catalog.add_folder(&ws, "Band", bookmark("old"), files.clone()).unwrap();
        let more = [files.clone(), vec![file("c.mp3", 3, 1)]].concat();
        let (again, changes) = catalog.add_folder(&ws, "Band", bookmark("new"), more).unwrap();
        assert_eq!((&again, changes.added), (&id, 1));
        assert_eq!(catalog.folder(&id).unwrap().bookmark.reveal(), "new");
        // Another folder that happens to have the same name.
        let (other, _) = catalog.add_folder(&ws, "Band", bookmark("x"), vec![file("z.mp3", 1, 1)]).unwrap();
        assert_ne!(other, id);
        assert_eq!(catalog.folders.len(), 2);
    }

    #[test]
    fn the_apps_own_library_is_refused() {
        let (_dir, ws) = workspace();
        library_song(&ws, "tune-1", b"one");
        let mut catalog = Catalog::default();
        for own in ["songs/tune-1/source.mp3", "tune-1/stems/drums.flac", "Joshua+/songs/tune-1/takes/take-1.wav"] {
            let result = catalog.add_folder(&ws, "Joshua+", bookmark("b"), vec![file(own, 1, 1)]);
            assert!(matches!(result, Err(CoreError::Rejected(RejectReason::NestedWorkspace))), "{own}");
        }
        assert!(catalog.add_folder(&ws, "Mine", bookmark("b"), vec![file("tune-2/source.mp3", 1, 1)]).is_ok());
    }

    #[test]
    fn thousands_of_songs_fit_and_too_many_are_refused() {
        let (_dir, ws) = workspace();
        library_song(&ws, "tune-1", b"one");
        let many =
            |n: usize| (0..n).map(|i| file(&format!("Artist {}/Album/{i:05} Song.mp3", i % 97), i as u64, 1)).collect();
        let mut catalog = Catalog::default();
        let (id, _) = catalog.add_folder(&ws, "All", bookmark("b"), many(MAX_SONGS)).unwrap();
        let first = catalog.folder(&id).unwrap().songs[4_321].clone();
        catalog.note(Import::from_folder("tune-1", &id, &first));
        catalog.save(&ws).unwrap();

        let started = std::time::Instant::now();
        let mut catalog = Catalog::load(&ws).unwrap();
        let list = catalog.list(&ws);
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
        assert_eq!(list[0].songs.len(), MAX_SONGS);
        assert_eq!(list[0].songs[4_321].song_id.as_deref(), Some("tune-1"));

        let full = |r: Result<Changes>| matches!(r, Err(CoreError::Rejected(RejectReason::TooLarge)));
        assert!(full(catalog.rescan(&ws, &id, many(MAX_SONGS + 1))));
        assert!(full(catalog.add_folder(&ws, "More", bookmark("b"), many(1)).map(|r| r.1)));
        catalog.rescan(&ws, &id, many(5_000)).unwrap();
        for n in 1..MAX_FOLDERS {
            catalog.add_folder(&ws, &format!("Folder {n}"), bookmark("b"), vec![]).unwrap();
        }
        assert!(full(catalog.add_folder(&ws, "One more", bookmark("b"), vec![]).map(|r| r.1)));
        catalog.save(&ws).unwrap();
    }

    #[test]
    fn titles_are_readable() {
        for (name, title) in [
            ("Asa Branca.mp3", "Asa Branca"),
            ("01 Asa Branca.mp3", "Asa Branca"),
            ("07. Asa Branca.flac", "Asa Branca"),
            ("7 - Asa Branca.flac", "Asa Branca"),
            ("1-07 Asa Branca.m4a", "Asa Branca"),
            ("01_asa_branca.mp3", "asa branca"),
            ("AC_DC - T.N.T..mp3", "AC_DC - T.N.T."),
            ("99 Luftballons.mp3", "99 Luftballons"),
            ("10,000 Reasons.mp3", "10,000 Reasons"),
            ("1979.mp3", "1979"),
            ("01.mp3", "01"),
            ("3 - .mp3", "3 -"),
            ("24-7 Blues.mp3", "24-7 Blues"),
            ("夜に駆ける.mp3", "夜に駆ける"),
            ("\u{202E}.mp3", "Untitled"),
        ] {
            assert_eq!(title_of(name), title, "{name}");
        }
    }

    proptest! {
        /// Whatever the system lists, the catalogue can be written, is read
        /// back as it was, and holds no path that leaves the folder.
        #[test]
        fn any_listing_survives(names in prop::collection::vec("(\\PC|[./\\\\:0-9]){0,12}(\\.mp3)?", 0..30), name in ".*") {
            let (_dir, ws) = workspace();
            let mut catalog = Catalog::default();
            let files = names.iter().map(|n| file(n, 1, 1)).collect();
            catalog.add_folder(&ws, &name, bookmark("b"), files).unwrap();
            catalog.save(&ws).unwrap();
            let read = Catalog::load(&ws).unwrap();
            prop_assert_eq!(&read, &catalog);
            for song in &read.folders[0].songs {
                // As a phone sees it, wherever this runs: to Windows, "a:" is a drive.
                prop_assert!(song.path.split('/').all(|part| !matches!(part, "" | "." | "..")), "{}", song.path);
            }
            prop_assert_eq!(read.list(&ws)[0].songs.len(), read.folders[0].songs.len());
        }

        #[test]
        fn a_copy_keeps_the_key_of_its_file(name in "\\PC{0,90}") {
            let first = file_key(&format!("{name}.mp3"));
            prop_assert_eq!(file_key(&first), first);
        }
    }
}
