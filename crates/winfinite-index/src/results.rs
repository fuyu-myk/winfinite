//! Collects the best results that a caller may see.

use crate::catalog::{FolderRef, Visibility, Volume};
use crate::index::{FileId, Index, Metadata, Parent};
use crate::search::{Found, Pass, SearchLimits, SearchPlan};
use std::cmp::{Ordering, Reverse};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};
use winfinite_core::{BackendError, SearchHit, Sort, wtf8};

const FIRST_PAGE: usize = 256;
const LARGEST_PAGE: usize = 4096;

struct Place {
    volume: usize,
    /// WTF-8.
    path: Vec<u8>,
    /// The folders above with the length of each one's path, from the root down.
    folders: Vec<(FileId, usize)>,
}

pub(crate) struct Match {
    place: Place,
    name: Vec<u8>,
    is_dir: bool,
    metadata: Option<Metadata>,
    score: i32,
}

/// What is known about the folders of one volume during a search.
#[derive(Default)]
struct Folders {
    listable: HashSet<FileId>,
    hidden: HashSet<FileId>,
}

pub(crate) struct Results<'a> {
    volumes: &'a [Arc<Volume>],
    plan: &'a SearchPlan<'a>,
    limits: SearchLimits<'a>,
    visibility: &'a mut dyn Visibility,
    folders: Vec<Folders>,
    /// The time was up before everything was looked at.
    pub is_cut_short: bool,
}

impl<'a> Results<'a> {
    pub fn new(
        volumes: &'a [Arc<Volume>],
        plan: &'a SearchPlan<'a>,
        limits: SearchLimits<'a>,
        visibility: &'a mut dyn Visibility,
    ) -> Results<'a> {
        Results {
            volumes,
            plan,
            limits,
            visibility,
            folders: volumes.iter().map(|_| Folders::default()).collect(),
            is_cut_short: false,
        }
    }

    /// Asks about folders that are likely to be hidden before the first scan. Otherwise the time
    /// that a search takes would say more about what is in them.
    pub fn look_ahead(&mut self) -> Result<(), BackendError> {
        for (number, volume) in self.volumes.iter().enumerate() {
            let places: Vec<Place> = {
                let state = volume.read();
                let index = &state.index;
                let named = self.plan.scopes(index, volume.root(), self.limits)?;
                let entries = state.user_folders().iter().copied().chain(named);
                let place = |entry| {
                    let mut place = locate(number, volume.root(), index, entry)?;
                    place.folders.push((index.id(entry), place.path.len()));
                    Some(place)
                };
                entries.filter_map(place).collect()
            };
            for place in places {
                self.limits.check()?;
                self.is_visible(&place);
            }
        }
        Ok(())
    }

    /// Up to `wanted` visible matches, best first. Everything below a folder that turns out to be
    /// hidden is left out of the next scan, so each round gets further than the one before. When
    /// the time is up, whatever was found has to do.
    pub fn best(&mut self, pass: Pass, wanted: usize) -> Result<Vec<Match>, BackendError> {
        let mut page = FIRST_PAGE.max(wanted);
        let mut best = Vec::new();
        loop {
            match self.round(pass, page, wanted, &mut best) {
                Ok(true) => return Ok(best),
                Ok(false) => page = page.max(LARGEST_PAGE.min(page * 2)),
                Err(BackendError::TimedOut) if !best.is_empty() => {
                    self.is_cut_short = true;
                    return Ok(best);
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Looks at one page of matches and returns whether that was enough. A page that wasn't finished
    /// only counts if it still has more than the one before.
    fn round(
        &mut self,
        pass: Pass,
        page: usize,
        wanted: usize,
        best: &mut Vec<Match>,
    ) -> Result<bool, BackendError> {
        let (matches, is_all) = self.find(pass, page)?;
        let mut visible = Vec::new();
        let mut result = Ok(is_all);
        for found in matches {
            if let Err(error) = self.limits.check() {
                result = Err(error);
                break;
            }
            if self.is_visible(&found.place) {
                visible.push(found);
            }
            if visible.len() == wanted {
                result = Ok(true);
                break;
            }
        }
        if result.is_ok() || visible.len() > best.len() {
            *best = visible;
        }
        result
    }

    /// The best `page` matches, and whether there are no others.
    fn find(&self, pass: Pass, page: usize) -> Result<(Vec<Match>, bool), BackendError> {
        let mut matches = Vec::new();
        let mut matched = 0;
        for (number, volume) in self.volumes.iter().enumerate() {
            let hidden = &self.folders[number].hidden;
            let state = volume.read();
            let index = &state.index;
            let found = self
                .plan
                .run(index, volume.root(), pass, page, hidden, self.limits)?;
            matched += found.matched;
            let described = found.items.into_iter();
            matches
                .extend(described.filter_map(|item| describe(number, volume.root(), index, item)));
        }
        self.sort(&mut matches);
        matches.truncate(page);
        Ok((matches, matched <= page))
    }

    pub fn sort(&self, matches: &mut [Match]) {
        let sort = self.plan.sort();
        matches.sort_unstable_by(|a, b| compare(sort, a, b));
    }

    fn is_visible(&mut self, place: &Place) -> bool {
        place
            .folders
            .iter()
            .all(|&(id, end)| self.may_list(place, id, end))
    }

    fn may_list(&mut self, place: &Place, id: FileId, end: usize) -> bool {
        let known = &mut self.folders[place.volume];
        if known.listable.contains(&id) || known.hidden.contains(&id) {
            return known.listable.contains(&id);
        }
        let volume = &self.volumes[place.volume];
        let allowed = wtf8::to_path(&place.path[..end]).is_ok_and(|path| {
            self.visibility.may_list(&FolderRef {
                volume: volume.root(),
                lookup: volume.lookup(),
                id,
                path: &path,
            })
        });
        match allowed {
            true => known.listable.insert(id),
            false => known.hidden.insert(id),
        };
        allowed
    }
}

fn describe(volume: usize, root: &str, index: &Index, found: Found) -> Option<Match> {
    let entry = found.entry as usize;
    Some(Match {
        place: locate(volume, root, index, entry)?,
        name: index.folded_name(entry).to_vec(),
        is_dir: index.is_dir(entry),
        metadata: index.metadata(entry),
        score: found.score,
    })
}

fn locate(volume: usize, root: &str, index: &Index, entry: usize) -> Option<Place> {
    let separator = if root.contains('\\') { b'\\' } else { b'/' };
    let mut path = root.as_bytes().to_vec();
    if path.last() != Some(&separator) {
        path.push(separator);
    }
    let root_end = path.len();
    path.extend_from_slice(&index.relative_path(entry, separator)?);
    let mut folders = Vec::new();
    let mut end = path.len();
    let mut current = entry;
    while let Parent::Entry(parent) = index.parent_entry(current) {
        end = root_end + memchr::memrchr(separator, &path[root_end..end])?;
        folders.push((index.id(parent), end));
        current = parent;
    }
    folders.push((index.root(), root_end));
    folders.reverse();
    Some(Place {
        volume,
        path,
        folders,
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
        .then_with(|| a.place.path.cmp(&b.place.path))
}

/// `None` when this system can't express the path.
pub(crate) fn to_hit(found: Match) -> Option<SearchHit> {
    Some(SearchHit {
        path: wtf8::to_path(&found.place.path).ok()?,
        is_dir: found.is_dir,
        size: found
            .metadata
            .filter(|_| !found.is_dir)
            .map(|metadata| metadata.size),
        modified: found
            .metadata
            .map(|metadata| UNIX_EPOCH + Duration::from_secs(u64::from(metadata.modified))),
    })
}
