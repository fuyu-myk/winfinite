use crate::shelf::{FileKind, Shelf};
use iced::widget::image::Handle;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use winfinite_platform::drag::Effect;

/// What the shelf page shows.
#[derive(Debug)]
pub struct Tray {
    pub shelf: Shelf,
    /// What happens to files that are dragged from here.
    pub effect: Effect,
    /// Without a picture if none could be made.
    thumbnails: HashMap<PathBuf, Option<Handle>>,
}

impl Default for Tray {
    fn default() -> Self {
        Tray {
            shelf: Shelf::default(),
            effect: Effect::Copy,
            thumbnails: HashMap::new(),
        }
    }
}

impl Tray {
    pub fn thumbnail(&self, path: &Path) -> Option<&Handle> {
        self.thumbnails.get(path)?.as_ref()
    }

    /// Pictures that have no thumbnail yet. Those of files that left are dropped.
    pub fn without_thumbnail(&mut self) -> Vec<PathBuf> {
        let is_picture = |item: &&crate::shelf::Item| item.kind() == FileKind::Picture;
        let items = self.shelf.items().iter().filter(is_picture);
        let pictures: Vec<PathBuf> = items.map(|item| item.path.clone()).collect();
        self.thumbnails.retain(|path, _| pictures.contains(path));
        let is_new = |path: &PathBuf| !self.thumbnails.contains_key(path);
        pictures.into_iter().filter(is_new).collect()
    }

    pub fn set_thumbnail(&mut self, path: PathBuf, picture: Option<Handle>) {
        self.thumbnails.insert(path, picture);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_are_wanted_once_and_leave_with_their_file() {
        let folder = std::env::temp_dir();
        let [picture, text] = ["a.png", "b.txt"].map(|name| folder.join(name));
        let mut tray = Tray::default();
        tray.shelf.add([picture.clone(), text]);
        assert_eq!(tray.without_thumbnail(), vec![picture.clone()]);
        let handle = Handle::from_rgba(1, 1, vec![0; 4]);
        tray.set_thumbnail(picture.clone(), Some(handle));
        assert!(tray.without_thumbnail().is_empty());
        assert!(tray.thumbnail(&picture).is_some());
        tray.shelf.remove(&picture);
        tray.without_thumbnail();
        assert!(tray.thumbnail(&picture).is_none());
        // Pictures that can't be read aren't tried again and again.
        tray.shelf.add([picture.clone()]);
        assert_eq!(tray.without_thumbnail(), vec![picture.clone()]);
        tray.set_thumbnail(picture, None);
        assert!(tray.without_thumbnail().is_empty());
    }
}
