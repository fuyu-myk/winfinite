use crate::index::{Change, FileId, Index, IndexError, Metadata};
use crate::search::{Found, SearchLimits, SearchPlan};
use crate::snapshot::{JournalPosition, Snapshot, SnapshotError};
use std::cmp::{Ordering, Reverse};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, UNIX_EPOCH};
use winfinite_core::{
    BackendError, BackendStatus, CancelToken, Capabilities, SearchBackend, SearchHit,
    SearchRequest, SearchResponse, Sort, wtf8,
};

const CHANGES_PER_LOCK: usize = 512;
const PAGE_GROWTH: usize = 8;
const MIN_FILTERED_PAGE: usize = 256;

/// One searchable volume or folder tree.
pub struct Volume {
    root: String,
    state: RwLock<VolumeState>,
}

pub struct VolumeState {
    pub index: Index,
    pub metadata_complete: bool,
}

impl Volume {
    /// `root` is the path prefix of every entry, such as `C:\`.
    pub fn new(root: impl Into<String>, index: Index, metadata_complete: bool) -> Volume {
        Volume {
            root: root.into(),
            state: RwLock::new(VolumeState {
                index,
                metadata_complete,
            }),
        }
    }

    pub fn root(&self) -> &str {
        &self.root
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

    pub fn set_metadata_complete(&self, complete: bool) {
        self.write().metadata_complete = complete;
    }

    pub fn save(&self, position: JournalPosition, path: &Path) -> Result<(), SnapshotError> {
        let state = self.read();
        Snapshot::save(&state.index, position, state.metadata_complete, path)
    }
}

/// A folder that contains a search result.
pub struct FolderRef<'a> {
    pub volume: &'a str,
    pub id: FileId,
    pub path: &'a Path,
}

/// Decides which results a caller may see. Asked once per result, so implementations should cache.
pub trait Visibility {
    fn is_visible(&mut self, folder: &FolderRef<'_>) -> bool;
}

struct Everyone;

impl Visibility for Everyone {
    fn is_visible(&mut self, _: &FolderRef<'_>) -> bool {
        true
    }
}

/// Every volume that is ready to search.
#[derive(Default)]
pub struct Catalog {
    volumes: RwLock<Vec<Arc<Volume>>>,
    status: RwLock<Option<BackendStatus>>,
}

struct Match {
    volume: usize,
    folder: FileId,
    folder_path: PathBuf,
    path: PathBuf,
    name: Vec<u8>,
    is_dir: bool,
    metadata: Option<Metadata>,
    score: i32,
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
        self.search_paged(request, limits, visibility, MIN_FILTERED_PAGE)
    }

    fn search_paged(
        &self,
        request: &SearchRequest,
        limits: SearchLimits<'_>,
        visibility: &mut dyn Visibility,
        min_page: usize,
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
        response.partial_metadata =
            plan.uses_metadata() && volumes.iter().any(|v| !v.read().metadata_complete);
        let mut page = min_page.max(request.limit + 1);
        loop {
            let (matches, matched) = find(&volumes, &plan, page, limits)?;
            let exhausted = matched <= page;
            let mut hits = Vec::new();
            let mut more = false;
            for found in matches {
                limits.check()?;
                let visible = visibility.is_visible(&FolderRef {
                    volume: &volumes[found.volume].root,
                    id: found.folder,
                    path: &found.folder_path,
                });
                if visible && hits.len() == request.limit {
                    more = true;
                    break;
                }
                if visible {
                    hits.push(to_hit(found));
                }
            }
            if more || exhausted {
                response.hits = hits;
                response.truncated = more;
                return Ok(response);
            }
            page = page.saturating_mul(PAGE_GROWTH);
        }
    }
}

fn find(
    volumes: &[Arc<Volume>],
    plan: &SearchPlan<'_>,
    page: usize,
    limits: SearchLimits<'_>,
) -> Result<(Vec<Match>, usize), BackendError> {
    let mut matches = Vec::new();
    let mut matched = 0;
    for (number, volume) in volumes.iter().enumerate() {
        let state = volume.read();
        let found = plan.run(&state.index, &volume.root, page, limits)?;
        matched += found.matched;
        matches.extend(
            found
                .items
                .into_iter()
                .filter_map(|item| describe(number, &volume.root, &state.index, item)),
        );
    }
    let sort = plan.sort();
    matches.sort_unstable_by(|a, b| compare(sort, a, b));
    matches.truncate(page);
    Ok((matches, matched))
}

fn describe(volume: usize, root: &str, index: &Index, found: Found) -> Option<Match> {
    let entry = found.entry as usize;
    let separator = if root.contains('\\') { b'\\' } else { b'/' };
    let relative = index.relative_path(entry, separator)?;
    let mut path = root.as_bytes().to_vec();
    if path.last() != Some(&separator) {
        path.push(separator);
    }
    let prefix = path.len();
    path.extend_from_slice(&relative);
    let folder_end = memchr::memrchr(separator, &path[prefix..]).map_or(prefix, |at| prefix + at);
    Some(Match {
        volume,
        folder: index.parent_id(entry),
        folder_path: wtf8::to_path(&path[..folder_end]).ok()?,
        path: wtf8::to_path(&path).ok()?,
        name: index.folded_name(entry).to_vec(),
        is_dir: index.is_dir(entry),
        metadata: index.metadata(entry),
        score: found.score,
    })
}

fn compare(sort: Sort, a: &Match, b: &Match) -> Ordering {
    let modified = |m: &Match| Reverse(m.metadata.map_or(0, |metadata| metadata.modified));
    let size = |m: &Match| Reverse(m.metadata.map_or(0, |metadata| metadata.size));
    let primary = match sort {
        Sort::Relevance => Reverse(a.score)
            .cmp(&Reverse(b.score))
            .then_with(|| modified(a).cmp(&modified(b))),
        Sort::Modified => modified(a).cmp(&modified(b)),
        Sort::Size => size(a).cmp(&size(b)),
        Sort::Name => Ordering::Equal,
    };
    primary
        .then_with(|| a.name.cmp(&b.name))
        .then_with(|| a.path.cmp(&b.path))
}

fn to_hit(found: Match) -> SearchHit {
    SearchHit {
        path: found.path,
        is_dir: found.is_dir,
        size: found
            .metadata
            .filter(|_| !found.is_dir)
            .map(|metadata| metadata.size),
        modified: found
            .metadata
            .map(|metadata| UNIX_EPOCH + Duration::from_secs(u64::from(metadata.modified))),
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
        self.search_paged(request, limits, &mut Everyone, 0)
    }
}
