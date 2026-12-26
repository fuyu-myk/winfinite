use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KnownFolder {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
}

impl KnownFolder {
    pub const ALL: [KnownFolder; 7] = [
        KnownFolder::Home,
        KnownFolder::Desktop,
        KnownFolder::Documents,
        KnownFolder::Downloads,
        KnownFolder::Pictures,
        KnownFolder::Music,
        KnownFolder::Videos,
    ];

    pub fn alias(self) -> &'static str {
        match self {
            KnownFolder::Home => "home",
            KnownFolder::Desktop => "desktop",
            KnownFolder::Documents => "documents",
            KnownFolder::Downloads => "downloads",
            KnownFolder::Pictures => "pictures",
            KnownFolder::Music => "music",
            KnownFolder::Videos => "videos",
        }
    }

    pub fn from_alias(alias: &str) -> Option<KnownFolder> {
        KnownFolder::ALL
            .into_iter()
            .find(|folder| folder.alias().eq_ignore_ascii_case(alias))
    }
}

/// Resolves folder aliases for the current user.
pub trait FolderResolver: Send + Sync {
    fn resolve(&self, folder: KnownFolder) -> Option<PathBuf>;
}

impl<F> FolderResolver for F
where
    F: Fn(KnownFolder) -> Option<PathBuf> + Send + Sync,
{
    fn resolve(&self, folder: KnownFolder) -> Option<PathBuf> {
        self(folder)
    }
}
