//! Files that wait to be dragged somewhere else. Only their places are remembered.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};
use winfinite_core::Kind;
use winfinite_platform::drag::Effect;

const MOST: usize = 100;

/// What a file looks like on the shelf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Picture,
    Document,
    Table,
    Music,
    Video,
    Pdf,
    Folder,
    Archive,
    Code,
    Program,
    Other,
}

impl FileKind {
    pub fn of(path: &Path, is_folder: bool) -> FileKind {
        if is_folder {
            return FileKind::Folder;
        }
        let extension = path.extension().unwrap_or_default();
        let extension = extension.to_string_lossy().to_lowercase();
        match extension.as_str() {
            "pdf" => return FileKind::Pdf,
            "xls" | "xlsx" | "xlsm" | "ods" | "csv" | "tsv" | "numbers" => return FileKind::Table,
            _ => {}
        }
        match Kind::from_extension(&extension) {
            Some(Kind::Image) => FileKind::Picture,
            Some(Kind::Video) => FileKind::Video,
            Some(Kind::Audio) => FileKind::Music,
            Some(Kind::Document) => FileKind::Document,
            Some(Kind::Code) => FileKind::Code,
            Some(Kind::Archive) => FileKind::Archive,
            Some(Kind::App) => FileKind::Program,
            Some(Kind::Folder) | None => FileKind::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub is_folder: bool,
    /// It was moved, deleted, or is on a drive that isn't there.
    pub is_missing: bool,
}

impl Item {
    fn new(path: PathBuf) -> Item {
        Item {
            path,
            is_folder: false,
            is_missing: false,
        }
    }

    pub fn kind(&self) -> FileKind {
        FileKind::of(&self.path, self.is_folder)
    }

    /// A whole drive has no name of its own.
    pub fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.to_string_lossy().into_owned()
    }
}

/// Looks for the files. Drives in a network can take long to answer, so call it on a background
/// thread, and hand the result to [`Shelf::update`].
pub fn look(paths: Vec<PathBuf>) -> Vec<Item> {
    let look = |path: PathBuf| match fs::metadata(&path) {
        Ok(about) => Item {
            is_folder: about.is_dir(),
            ..Item::new(path)
        },
        Err(e) => Item {
            // Others, such as a missing permission, say that there is something.
            is_missing: e.kind() != io::ErrorKind::PermissionDenied,
            ..Item::new(path)
        },
    };
    paths.into_iter().map(look).collect()
}

/// The newest comes last. Loaded and saved with [`crate::store`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Saved", into = "Saved")]
pub struct Shelf {
    items: Vec<Item>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    files: Vec<String>,
}

impl From<Saved> for Shelf {
    fn from(saved: Saved) -> Shelf {
        let mut shelf = Shelf::default();
        shelf.add(saved.files.into_iter().map(PathBuf::from));
        shelf
    }
}

impl From<Shelf> for Saved {
    /// Leaves out the few names that no text can hold.
    fn from(shelf: Shelf) -> Saved {
        let paths = shelf.items.into_iter().map(|item| item.path);
        let texts = paths.filter_map(|path| path.into_os_string().into_string().ok());
        Saved {
            files: texts.collect(),
        }
    }
}

impl Shelf {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|item| item.path.clone()).collect()
    }

    pub fn is_full(&self) -> bool {
        self.items.len() >= MOST
    }

    /// Returns whether anything was new and fitted. Doesn't look at the files, see [`look`].
    pub fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> bool {
        let before = self.items.len();
        for path in paths.into_iter().filter(|path| path.is_absolute()) {
            if self.items.iter().any(|item| is_same(&item.path, &path)) {
                continue;
            }
            if self.items.len() < MOST {
                self.items.push(Item::new(path));
            }
        }
        self.items.len() > before
    }

    /// Takes in what [`look`] found. What left the shelf in the meantime stays away.
    pub fn update(&mut self, looked: Vec<Item>) {
        for found in looked {
            if let Some(item) = self.items.iter_mut().find(|item| item.path == found.path) {
                *item = found;
            }
        }
    }

    pub fn remove(&mut self, path: &Path) {
        self.items.retain(|item| item.path != path);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Files that were moved leave the shelf. After a copy they stay for the next place.
    pub fn after_drag(&mut self, paths: &[PathBuf], effect: Option<Effect>) {
        if effect == Some(Effect::Move) {
            self.items.retain(|item| !paths.contains(&item.path));
        }
    }
}

/// Windows doesn't care about case.
fn is_same(one: &Path, other: &Path) -> bool {
    one == other || one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;

    fn path(name: &str) -> PathBuf {
        let root = if cfg!(windows) { "C:\\" } else { "/" };
        Path::new(root).join(name)
    }

    fn shelf(names: &[&str]) -> Shelf {
        let mut shelf = Shelf::default();
        assert!(shelf.add(names.iter().map(|name| path(name))));
        assert!(!shelf.add([path(names[0])]));
        shelf
    }

    fn names(shelf: &Shelf) -> Vec<String> {
        shelf.items().iter().map(Item::name).collect()
    }

    #[test]
    fn each_file_is_there_once() {
        let mut shelf = shelf(&["a.txt", "b.txt", "A.TXT"]);
        assert_eq!(names(&shelf), ["a.txt", "b.txt"]);
        shelf.add([PathBuf::from("relative.txt"), PathBuf::new()]);
        assert_eq!(shelf.items().len(), 2);
        shelf.remove(&path("a.txt"));
        assert_eq!(names(&shelf), ["b.txt"]);
        shelf.clear();
        assert!(shelf.items().is_empty());
    }

    #[test]
    fn a_full_shelf_tells_what_did_not_fit() {
        let mut shelf = Shelf::default();
        let many = |range: std::ops::Range<usize>| range.map(|number| path(&number.to_string()));
        assert!(shelf.add(many(0..MOST - 1)));
        assert!(shelf.add(many(MOST - 2..MOST + 2)));
        assert!(!shelf.add(many(MOST + 1..MOST + 2)));
        assert_eq!(shelf.items().len(), MOST);
        assert_eq!(names(&shelf)[MOST - 1], (MOST - 1).to_string());
    }

    #[test]
    fn only_moved_files_leave_after_a_drag() {
        let mut shelf = shelf(&["a", "b", "c"]);
        let dragged = [path("a"), path("c")];
        shelf.after_drag(&dragged, None);
        shelf.after_drag(&dragged, Some(Effect::Copy));
        assert_eq!(names(&shelf), ["a", "b", "c"]);
        shelf.after_drag(&dragged, Some(Effect::Move));
        assert_eq!(names(&shelf), ["b"]);
    }

    #[test]
    fn missing_files_are_told_apart() {
        let folder = tempfile::tempdir().unwrap();
        let there = folder.path().join("there.txt");
        fs::write(&there, "").unwrap();
        let gone = folder.path().join("gone.txt");
        let mut shelf = Shelf::default();
        shelf.add([folder.path().to_owned(), there, gone.clone()]);
        assert_eq!(shelf.items()[0].kind(), FileKind::Other);
        let looked = look(shelf.paths());
        shelf.update(looked.clone());
        let state = |item: &Item| (item.kind(), item.is_missing);
        let expected = [
            (FileKind::Folder, false),
            (FileKind::Document, false),
            (FileKind::Document, true),
        ];
        assert_eq!(
            shelf.items().iter().map(state).collect::<Vec<_>>(),
            expected
        );
        shelf.remove(&gone);
        shelf.update(looked);
        assert_eq!(shelf.items().len(), 2);
    }

    #[test]
    fn it_survives_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("shelf.toml");
        let kept = shelf(&["a \"quoted\" name.txt", "ü 🎉"]);
        store::save(&file, &kept).unwrap();
        assert_eq!(store::load(&file), (kept, None));
        let written = shelf(&["a"]);
        fs::write(&file, "files = [\"relative\", 1]").unwrap();
        let (none, error) = store::load::<Shelf>(&file);
        assert!(none.items().is_empty() && error.is_some());
        fs::write(&file, toml::to_string(&written).unwrap() + "unknown = 1\n").unwrap();
        assert_eq!(store::load(&file), (written, None));
        fs::write(&file, "").unwrap();
        assert_eq!(store::load(&file), (Shelf::default(), None));
    }

    #[test]
    fn kinds_follow_the_extension() {
        let cases = [
            ("a.PNG", FileKind::Picture),
            ("a.docx", FileKind::Document),
            ("a.pptx", FileKind::Document),
            ("a.xlsx", FileKind::Table),
            ("a.csv", FileKind::Table),
            ("a.mp3", FileKind::Music),
            ("a.mp4", FileKind::Video),
            ("a.pdf", FileKind::Pdf),
            ("a.tar.gz", FileKind::Archive),
            ("a.rs", FileKind::Code),
            ("a.exe", FileKind::Program),
            ("a.unknown", FileKind::Other),
            ("a", FileKind::Other),
            (".png", FileKind::Other),
        ];
        for (name, expected) in cases {
            assert_eq!(FileKind::of(&path(name), false), expected, "{name}");
        }
        assert_eq!(FileKind::of(&path("a.png"), true), FileKind::Folder);
    }
}
