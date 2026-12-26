use super::folders::{id_of, open_by_id, open_by_path, open_root, serial_number};
use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winfinite_index::{FileId, FolderRef, Lookup, Visibility};
use winfinite_ipc::pipe::Pipe;

const REMEMBER_FOR: Duration = Duration::from_secs(20);
const MAX_REMEMBERED: usize = 8192;

#[derive(PartialEq, Eq, Hash)]
struct Folder {
    volume: String,
    serial: u32,
    id: FileId,
    /// Ids mean nothing without a path if the index made them up.
    path: Option<PathBuf>,
}

impl Folder {
    fn new(folder: &FolderRef<'_>) -> Folder {
        let by_path = matches!(folder.lookup, Lookup::Path { .. });
        Folder {
            volume: folder.volume.to_owned(),
            serial: folder.lookup.serial(),
            id: folder.id,
            path: by_path.then(|| folder.path.to_owned()),
        }
    }
}

struct Verdict {
    allowed: bool,
    expires: Instant,
}

/// What one client has been found to be allowed to list.
#[derive(Default)]
pub struct Verdicts(HashMap<Folder, Verdict>);

/// Shows a client only what it could find by browsing from the drive's root. Lives for one search.
pub struct ClientView<'a> {
    client: &'a Pipe,
    verdicts: &'a mut Verdicts,
    roots: HashMap<String, Option<File>>,
}

impl<'a> ClientView<'a> {
    pub fn new(client: &'a Pipe, verdicts: &'a mut Verdicts) -> ClientView<'a> {
        ClientView {
            client,
            verdicts,
            roots: HashMap::new(),
        }
    }
}

impl Visibility for ClientView<'_> {
    fn may_list(&mut self, folder: &FolderRef<'_>) -> bool {
        let key = Folder::new(folder);
        let now = Instant::now();
        let Verdicts(known) = &mut *self.verdicts;
        if let Some(verdict) = known.get(&key).filter(|verdict| verdict.expires > now) {
            return verdict.allowed;
        }
        let root = self
            .roots
            .entry(folder.volume.to_owned())
            .or_insert_with(|| same_drive(folder.volume, folder.lookup).ok());
        let allowed = match (root, self.client.impersonate()) {
            (Some(root), Ok(_client)) => can_list(root, folder).unwrap_or(false),
            _ => false,
        };
        if known.len() >= MAX_REMEMBERED {
            known.clear();
        }
        let expires = now + REMEMBER_FOR;
        known.insert(key, Verdict { allowed, expires });
        allowed
    }
}

fn same_drive(root: &str, lookup: Lookup) -> io::Result<File> {
    let file = open_root(root)?;
    if serial_number(&file)? != lookup.serial() {
        return Err(io::Error::other("another drive is plugged in"));
    }
    Ok(file)
}

/// Lets Windows decide by opening the folder as the user of this thread.
fn can_list(root: &File, folder: &FolderRef<'_>) -> io::Result<bool> {
    match folder.lookup {
        Lookup::Id { .. } => open_by_id(root, folder.id).map(|_| true),
        Lookup::Path { has_ids, .. } => {
            let below = folder.path.strip_prefix(folder.volume);
            let found = open_by_path(root, below.map_err(io::Error::other)?)?;
            Ok(!has_ids || id_of(&found)? == folder.id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::folders::DriveFolders;
    use std::fs;
    use std::path::Path;
    use std::process::Command;
    use winfinite_core::CancelToken;
    use winfinite_index::Index;
    use winfinite_index::walk::{Folders, walk_folders};

    /// A temporary folder that stands in for a drive, so its path ends with a separator.
    struct Fixture {
        folder: tempfile::TempDir,
        root: String,
    }

    impl Fixture {
        fn new() -> Fixture {
            let folder = tempfile::tempdir().unwrap();
            let path = fs::canonicalize(folder.path()).unwrap();
            let path = path.to_str().unwrap().trim_start_matches(r"\\?\");
            let root = format!(r"{path}\");
            Fixture { folder, root }
        }

        fn path(&self, below: &str) -> PathBuf {
            Path::new(&self.root).join(below)
        }

        fn id(&self, below: &str) -> FileId {
            id_of(&open_root(self.path(below).to_str().unwrap()).unwrap()).unwrap()
        }

        fn serial(&self) -> u32 {
            serial_number(&open_root(&self.root).unwrap()).unwrap()
        }

        fn folders(&self, has_ids: bool) -> (Lookup, DriveFolders) {
            DriveFolders::new(open_root(&self.root).unwrap(), &self.root, has_ids).unwrap()
        }

        fn link(&self, link: &str, target: &str) {
            let made = Command::new("cmd")
                .args(["/c", "mklink", "/J", link, target])
                .current_dir(self.folder.path())
                .status();
            assert!(made.unwrap().success());
        }

        fn may_list(&self, lookup: Lookup, id: FileId, below: &str) -> bool {
            let root = same_drive(&self.root, lookup).unwrap();
            let folder = FolderRef {
                volume: &self.root,
                lookup,
                id,
                path: &self.path(below),
            };
            can_list(&root, &folder).unwrap_or(false)
        }
    }

    fn names(index: &Index) -> Vec<String> {
        let mut names: Vec<String> = index
            .paths(b'\\')
            .map(|path| String::from_utf8(path).unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn folders_are_found_by_id() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.path("folder")).unwrap();
        fs::write(fixture.path("file"), b"x").unwrap();
        let serial = fixture.serial();
        let may_list = |id| fixture.may_list(Lookup::Id { serial }, id, "ignored");
        let id = fixture.id("folder");
        assert!(may_list(id));
        let reused = FileId {
            sequence: id.sequence.wrapping_add(1),
            ..id
        };
        assert!(!may_list(reused));
        assert!(!may_list(fixture.id("file")));
        let other = Lookup::Id { serial: serial + 1 };
        assert!(same_drive(&fixture.root, other).is_err());
    }

    #[test]
    fn paths_are_followed_without_links() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.path(r"real\below")).unwrap();
        fixture.link("link", "real");
        let lookup = |has_ids| Lookup::Path {
            serial: fixture.serial(),
            has_ids,
        };
        for has_ids in [false, true] {
            let may_list = |real, below| fixture.may_list(lookup(has_ids), fixture.id(real), below);
            assert!(may_list("", ""));
            assert!(may_list("real", "real"));
            assert!(may_list(r"real\below", r"real\below"));
            assert!(!may_list(r"real\below", r"link\below"));
            assert!(!may_list("real", "missing"));
            assert_eq!(may_list(r"real\below", "real"), !has_ids);
        }
    }

    #[test]
    fn a_folder_swapped_after_it_was_listed_stays_hidden() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.path("private")).unwrap();
        let listed = fixture.id("private");
        fs::rename(fixture.path("private"), fixture.path("old")).unwrap();
        fs::create_dir(fixture.path("private")).unwrap();
        let lookup = Lookup::Path {
            serial: fixture.serial(),
            has_ids: true,
        };
        assert!(!fixture.may_list(lookup, listed, "private"));
    }

    #[test]
    fn a_walk_lists_everything_and_enters_no_links() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.path(r"a\b")).unwrap();
        fs::create_dir(fixture.path("empty")).unwrap();
        fixture.link("link", "a");
        for number in 0..2000 {
            let name = format!(r"a\b\file with a long name {number:04}.txt");
            fs::write(fixture.path(&name), b"hello").unwrap();
        }
        let root = Path::new(&fixture.root);
        let (_, folders) = fixture.folders(false);
        let index = walk_folders(root, &folders, &CancelToken::new()).unwrap();
        let names = names(&index);
        assert_eq!(names.len(), 2004);
        assert_eq!(names[2], r"a\b\file with a long name 0000.txt");

        // By id the root is that of the real drive, so only one folder is listed.
        let (_, folders) = fixture.folders(true);
        let listed = folders
            .list(fixture.id(r"a\b"), Path::new("ignored"))
            .unwrap();
        assert_eq!(listed.len(), 2000);
        let first = listed.iter().find(|item| item.name.ends_with(b"0000.txt"));
        assert_eq!(first.unwrap().metadata.unwrap().size, 5);
        let file = fs::File::open(fixture.path(r"a\b\file with a long name 0000.txt"));
        assert_eq!(first.unwrap().id, id_of(&file.unwrap()).unwrap());
    }

    #[test]
    fn swapping_a_folder_for_a_link_shows_nothing_new() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.path("private")).unwrap();
        fs::write(fixture.path(r"private\secret.txt"), b"x").unwrap();
        fs::create_dir(fixture.path("mine")).unwrap();
        fs::write(fixture.path(r"mine\own.txt"), b"x").unwrap();
        let found = fixture.id("mine");
        for has_ids in [true, false] {
            let (_, folders) = fixture.folders(has_ids);
            let list = || {
                let listed = folders.list(found, &fixture.path("mine"));
                let names = listed.unwrap_or_default().into_iter().map(|item| item.name);
                names.collect::<Vec<_>>()
            };
            assert_eq!(list(), [b"own.txt"]);
            fs::rename(fixture.path("mine"), fixture.path("moved")).unwrap();
            fixture.link("mine", "private");
            let through_link = list();
            assert!(!through_link.contains(&b"secret.txt".to_vec()));
            // By id it is still the same folder.
            assert_eq!(through_link.is_empty(), !has_ids);
            fs::remove_dir(fixture.path("mine")).unwrap();
            fs::rename(fixture.path("moved"), fixture.path("mine")).unwrap();
        }
    }
}
