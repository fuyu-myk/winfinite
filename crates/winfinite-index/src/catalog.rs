use crate::index::{Change, FileId, Index, IndexError};
use crate::results::{Results, to_hit};
use crate::search::{Pass, SearchLimits, SearchPlan};
use crate::snapshot::{JournalPosition, Snapshot, SnapshotError};
use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use winfinite_core::rank::FUZZY_BELOW;
use winfinite_core::{
    BackendError, BackendStatus, CancelToken, Capabilities, SearchBackend, SearchRequest,
    SearchResponse,
};

const CHANGES_PER_LOCK: usize = 512;

/// One searchable volume or folder tree.
pub struct Volume {
    root: String,
    lookup: Lookup,
    state: RwLock<VolumeState>,
}

pub struct VolumeState {
    pub index: Index,
}

impl Volume {
    /// `root` is the path prefix of every entry, such as `C:\`. The index has to use the ids of the
    /// file system.
    pub fn new(root: impl Into<String>, index: Index) -> Volume {
        Volume::with_lookup(root, index, Lookup::Id)
    }

    /// For an index with made-up ids of the drive with this serial number.
    pub fn walked(root: impl Into<String>, index: Index, serial: u64) -> Volume {
        Volume::with_lookup(root, index, Lookup::Path { serial })
    }

    fn with_lookup(root: impl Into<String>, index: Index, lookup: Lookup) -> Volume {
        Volume {
            root: root.into(),
            lookup,
            state: RwLock::new(VolumeState { index }),
        }
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn lookup(&self) -> Lookup {
        self.lookup
    }

    pub fn read(&self) -> RwLockReadGuard<'_, VolumeState> {
        self.state.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, VolumeState> {
        self.state.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Applies changes in small batches so that searches are never held up for long.
    pub fn apply(&self, changes: Vec<Change>) -> Result<(), IndexError> {
        let mut changes = changes.into_iter().peekable();
        while changes.peek().is_some() {
            let mut state = self.write();
            for change in changes.by_ref().take(CHANGES_PER_LOCK) {
                state.index.apply(change)?;
            }
        }
        if self.read().index.needs_compaction() {
            let compacted = self.read().index.compacted()?;
            self.write().index = compacted;
        }
        Ok(())
    }

    pub fn save(&self, position: JournalPosition, path: &Path) -> Result<(), SnapshotError> {
        Snapshot::save(&self.read().index, position, path)
    }
}

/// How the folders of a volume can be found on the disk again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// By id, because the index uses those of the file system.
    Id,
    /// By path, on the drive with this serial number.
    Path { serial: u64 },
}

/// A folder above a search result.
pub struct FolderRef<'a> {
    pub volume: &'a str,
    pub lookup: Lookup,
    pub id: FileId,
    pub path: &'a Path,
}

/// Decides which folders a caller may list. Asked about all folders above a result, from the root
/// down, and once per folder in each search.
pub trait Visibility {
    fn may_list(&mut self, folder: &FolderRef<'_>) -> bool;
}

struct Everyone;

impl Visibility for Everyone {
    fn may_list(&mut self, _: &FolderRef<'_>) -> bool {
        true
    }
}

/// Every volume that is ready to search.
#[derive(Default)]
pub struct Catalog {
    volumes: RwLock<Vec<Arc<Volume>>>,
    status: RwLock<Option<BackendStatus>>,
}

impl Catalog {
    pub fn new() -> Catalog {
        Catalog::default()
    }

    /// Adds a volume, replacing any other with the same root.
    pub fn insert(&self, volume: Arc<Volume>) {
        let mut volumes = self.volumes_mut();
        volumes.retain(|existing| existing.root != volume.root);
        volumes.push(volume);
        volumes.sort_by(|a, b| a.root.cmp(&b.root));
    }

    pub fn remove(&self, root: &str) {
        self.volumes_mut().retain(|volume| volume.root != root);
    }

    pub fn volumes(&self) -> Vec<Arc<Volume>> {
        self.volumes
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn volumes_mut(&self) -> RwLockWriteGuard<'_, Vec<Arc<Volume>>> {
        self.volumes.write().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_status(&self, status: BackendStatus) {
        *self.status.write().unwrap_or_else(PoisonError::into_inner) = Some(status);
    }

    /// Searches every volume and returns only results that `visibility` allows.
    pub fn search_visible(
        &self,
        request: &SearchRequest,
        limits: SearchLimits<'_>,
        visibility: &mut dyn Visibility,
    ) -> Result<SearchResponse, BackendError> {
        let mut response = SearchResponse {
            generation: request.generation,
            ..SearchResponse::default()
        };
        if request.query.is_empty() || request.limit == 0 {
            return Ok(response);
        }
        let volumes = self.volumes();
        if volumes.is_empty() {
            return Err(BackendError::NotReady(self.status()));
        }
        let plan = SearchPlan::new(&request.query, request.sort)?;
        let mut results = Results::new(&volumes, &plan, limits, visibility);
        let wanted = request.limit + 1;
        let mut found = results.best(Pass::Exact, wanted)?;
        // Only visible matches count, or the switch would tell that there are hidden ones.
        if found.len() < FUZZY_BELOW.min(request.limit) && plan.has_text() {
            found.extend(results.best(Pass::Fuzzy, wanted)?);
            results.sort(&mut found);
        }
        response.truncated = found.len() > request.limit;
        found.truncate(request.limit);
        response.hits = found.into_iter().filter_map(to_hit).collect();
        Ok(response)
    }
}

impl SearchBackend for Catalog {
    fn capabilities(&self) -> Capabilities {
        Capabilities::ALL
    }

    fn status(&self) -> BackendStatus {
        self.status
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or(BackendStatus::Starting)
    }

    fn search(
        &self,
        request: &SearchRequest,
        cancel: &CancelToken,
    ) -> Result<SearchResponse, BackendError> {
        let limits = SearchLimits {
            cancel,
            deadline: None,
        };
        self.search_visible(request, limits, &mut Everyone)
    }
}
