use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use winfinite_core::BackendStatus;
use winfinite_index::{Catalog, Volume};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolumeStatus {
    Loading,
    Scanning { files_seen: u64 },
    CatchingUp,
    Ready,
    Failed { reason: String },
}

/// The searchable volumes and what each of them is doing.
#[derive(Default)]
pub struct Board {
    catalog: Catalog,
    volumes: Mutex<BTreeMap<String, VolumeStatus>>,
}

impl Board {
    pub fn new() -> Board {
        Board::default()
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn set(&self, root: &str, status: VolumeStatus) {
        let mut volumes = self.lock();
        volumes.insert(root.to_owned(), status);
        self.catalog.set_status(overall(&volumes));
    }

    pub fn publish(&self, volume: Arc<Volume>, status: VolumeStatus) {
        let root = volume.root().to_owned();
        self.catalog.insert(volume);
        self.set(&root, status);
    }

    /// Removes a volume from the results but keeps showing why.
    pub fn fail(&self, root: &str, reason: String) {
        self.catalog.remove(root);
        self.set(root, VolumeStatus::Failed { reason });
    }

    /// Whether exiting now would throw away work.
    pub fn is_busy(&self) -> bool {
        self.lock()
            .values()
            .any(|status| !matches!(status, VolumeStatus::Ready | VolumeStatus::Failed { .. }))
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, VolumeStatus>> {
        self.volumes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The least finished volume decides, except that a failed one doesn't hide those that work.
fn overall(volumes: &BTreeMap<String, VolumeStatus>) -> BackendStatus {
    let any = |wanted: &VolumeStatus| volumes.values().any(|status| status == wanted);
    let scanned = volumes
        .values()
        .filter_map(|status| match status {
            VolumeStatus::Scanning { files_seen } => Some(*files_seen),
            _ => None,
        })
        .reduce(|a, b| a + b);
    if let Some(files_seen) = scanned {
        BackendStatus::Indexing { files_seen }
    } else if any(&VolumeStatus::Loading) || volumes.is_empty() {
        BackendStatus::Starting
    } else if any(&VolumeStatus::CatchingUp) {
        BackendStatus::CatchingUp
    } else if any(&VolumeStatus::Ready) {
        BackendStatus::Ready
    } else {
        let reasons = volumes.iter().filter_map(|(root, status)| match status {
            VolumeStatus::Failed { reason } => Some(format!("{root} {reason}")),
            _ => None,
        });
        BackendStatus::Unavailable {
            reason: reasons.collect::<Vec<_>>().join("; "),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_finished_volume_decides() {
        let board = Board::new();
        let failed = |reason: &str| VolumeStatus::Failed {
            reason: reason.to_owned(),
        };
        let steps = [
            ("C", VolumeStatus::Loading, BackendStatus::Starting),
            ("C", VolumeStatus::Ready, BackendStatus::Ready),
            ("D", failed("is locked"), BackendStatus::Ready),
            ("C", VolumeStatus::CatchingUp, BackendStatus::CatchingUp),
            (
                "E",
                VolumeStatus::Scanning { files_seen: 4 },
                BackendStatus::Indexing { files_seen: 4 },
            ),
            (
                "C",
                VolumeStatus::Scanning { files_seen: 3 },
                BackendStatus::Indexing { files_seen: 7 },
            ),
        ];
        for (root, status, expected) in steps {
            board.set(root, status);
            assert_eq!(
                winfinite_core::SearchBackend::status(board.catalog()),
                expected
            );
        }
        assert!(board.is_busy());
        for root in ["C", "D", "E"] {
            board.fail(root, "is gone".to_owned());
        }
        assert!(!board.is_busy());
        assert_eq!(
            winfinite_core::SearchBackend::status(board.catalog()),
            BackendStatus::Unavailable {
                reason: "C is gone; D is gone; E is gone".to_owned()
            }
        );
    }
}
