use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use winfinite_index::{FolderRef, Visibility};
use winfinite_ipc::pipe::Pipe;

const REMEMBER_FOR: Duration = Duration::from_secs(20);
const MAX_REMEMBERED: usize = 8192;

const FILE_LIST_DIRECTORY: u32 = 1;
const SHARE_ALL: u32 = 0x7;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

struct Verdict {
    allowed: bool,
    expires: Instant,
}

/// What one client has been found to be allowed to list.
#[derive(Default)]
pub struct Verdicts(HashMap<PathBuf, Verdict>);

/// Shows a client only what it could find by browsing from the drive's root.
pub struct ClientView<'a> {
    pub client: &'a Pipe,
    pub verdicts: &'a mut Verdicts,
}

impl Visibility for ClientView<'_> {
    fn is_visible(&mut self, folder: &FolderRef<'_>) -> bool {
        let mut path: Vec<&Path> = folder.path.ancestors().collect();
        path.reverse();
        path.into_iter().all(|folder| self.may_list(folder))
    }
}

impl ClientView<'_> {
    fn may_list(&mut self, folder: &Path) -> bool {
        let now = Instant::now();
        let Verdicts(known) = self.verdicts;
        if let Some(verdict) = known.get(folder)
            && verdict.expires > now
        {
            return verdict.allowed;
        }
        let allowed = can_list(self.client, folder);
        if known.len() >= MAX_REMEMBERED {
            known.clear();
        }
        let verdict = Verdict {
            allowed,
            expires: now + REMEMBER_FOR,
        };
        known.insert(folder.to_owned(), verdict);
        allowed
    }
}

/// Lets Windows decide by opening the folder as the client.
fn can_list(client: &Pipe, folder: &Path) -> bool {
    let Ok(_client) = client.impersonate() else {
        return false;
    };
    // The prefix turns off path rewriting, so that exactly the indexed folder is checked.
    let mut exact = OsString::from(r"\\?\");
    exact.push(folder);
    OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(SHARE_ALL)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(exact)
        .is_ok()
}
