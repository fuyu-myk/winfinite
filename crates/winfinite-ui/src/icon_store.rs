use crate::item::Item;
use iced::widget::image::Handle;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use winfinite_core::matcher::extension;
use winfinite_core::wtf8;
use winfinite_platform::apps::icon_path;
use winfinite_platform::icons::{self, Icon, is_shared_by_type};

const MAX_ICONS: usize = 200;
/// More than there are rows in view, so that nothing is tried again and again.
const MAX_FAILED: usize = 100;

#[derive(Default)]
struct Slot {
    handle: Option<Handle>,
    loading: Option<PathBuf>,
    /// Files without an icon, often because they are gone. That says nothing about others of the
    /// same type.
    failed: HashSet<PathBuf>,
    used: u64,
}

struct Wanted {
    key: String,
    path: PathBuf,
    size: u32,
}

/// Icons load on a thread of their own, so text never waits for them.
pub struct IconStore {
    slots: HashMap<String, Slot>,
    size: u32,
    clock: u64,
    wanted: Sender<Wanted>,
}

impl IconStore {
    pub fn start(loaded: impl Fn(String, Option<Icon>) + Send + 'static) -> IconStore {
        let (wanted, requests) = channel::<Wanted>();
        thread::spawn(move || {
            for wanted in requests {
                loaded(wanted.key, icons::load(&wanted.path, wanted.size));
            }
        });
        IconStore::new(wanted)
    }

    fn new(wanted: Sender<Wanted>) -> IconStore {
        IconStore {
            slots: HashMap::new(),
            size: 0,
            clock: 0,
            wanted,
        }
    }

    pub fn get(&self, item: &Item) -> Option<&Handle> {
        self.slots.get(&key(item))?.handle.as_ref()
    }

    /// Loads what is missing. `size` is in physical pixels.
    pub fn request<'a>(&mut self, items: impl Iterator<Item = &'a Item>, size: u32) {
        if size != self.size {
            self.slots.clear();
            self.size = size;
        }
        for item in items {
            self.clock += 1;
            let key = key(item);
            let path = match item {
                Item::App(app) => icon_path(&app.id),
                Item::File(hit) => hit.path.clone(),
            };
            let slot = self.slots.entry(key.clone()).or_default();
            slot.used = self.clock;
            if slot.handle.is_some() || slot.loading.is_some() || slot.failed.contains(&path) {
                continue;
            }
            slot.loading = Some(path.clone());
            // The thread only ends together with this store.
            self.wanted.send(Wanted { key, path, size }).ok();
        }
        self.evict();
    }

    /// After a failure, another request may find a file that does have the icon.
    pub fn loaded(&mut self, key: &str, icon: Option<Icon>) {
        let Some(slot) = self.slots.get_mut(key) else {
            return;
        };
        let path = slot.loading.take();
        match icon {
            Some(icon) => {
                slot.handle = Some(Handle::from_rgba(icon.width, icon.height, icon.pixels));
                slot.failed = HashSet::new();
            }
            None => {
                if slot.failed.len() >= MAX_FAILED {
                    slot.failed.clear();
                }
                slot.failed.extend(path);
            }
        }
    }

    fn evict(&mut self) {
        while self.slots.len() > MAX_ICONS {
            let oldest = self.slots.iter().min_by_key(|(_, slot)| slot.used);
            match oldest.map(|(key, _)| key.clone()) {
                Some(key) => self.slots.remove(&key),
                None => return,
            };
        }
    }
}

/// Most files share one icon per type, which keeps this small.
fn key(item: &Item) -> String {
    match item {
        Item::App(_) => item.key(),
        Item::File(hit) if hit.is_dir => "folder:".to_owned(),
        Item::File(hit) => {
            let path = wtf8::from_path(&hit.path);
            match extension(winfinite_core::matcher::file_name(&path)) {
                Some(ext) => {
                    let ext = String::from_utf8_lossy(ext).to_lowercase();
                    if is_shared_by_type(&ext) {
                        format!("type:{ext}")
                    } else {
                        item.key()
                    }
                }
                None => "file:".to_owned(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use winfinite_core::SearchHit;

    fn file(path: &str) -> Item {
        Item::File(SearchHit {
            path: PathBuf::from(path),
            is_dir: false,
            size: None,
            modified: None,
        })
    }

    #[test]
    fn files_of_a_type_share_an_icon_and_programs_do_not() {
        let same = [file(r"C:\a.pdf"), file(r"D:\other.PDF")];
        assert_eq!(key(&same[0]), key(&same[1]));
        assert_ne!(key(&file(r"C:\a.exe")), key(&file(r"C:\b.exe")));
    }

    #[test]
    fn a_missing_file_does_not_cost_its_type_the_icon() {
        let (wanted, requests) = channel();
        let mut store = IconStore::new(wanted);
        let files = [r"C:\gone.pdf", r"C:\also gone.pdf", r"C:\there.pdf"].map(file);
        for item in &files {
            store.request(files.iter(), 32);
            let Wanted { key, path, .. } = requests.try_recv().unwrap();
            assert!(matches!(item, Item::File(hit) if hit.path == path));
            let icon = path.ends_with(r"C:\there.pdf").then(|| Icon {
                width: 1,
                height: 1,
                pixels: vec![0; 4],
            });
            store.loaded(&key, icon);
        }
        store.request(files.iter(), 32);
        assert!(requests.try_recv().is_err());
        assert!(files.iter().all(|file| store.get(file).is_some()));
    }

    #[test]
    fn files_without_an_icon_are_tried_once() {
        let (wanted, requests) = channel();
        let mut store = IconStore::new(wanted);
        let files = [r"C:\gone.pdf", r"C:\also gone.pdf"].map(file);
        let mut tries = 0;
        store.request(files.iter(), 32);
        while let Ok(Wanted { key, .. }) = requests.try_recv() {
            tries += 1;
            store.loaded(&key, None);
            store.request(files.iter(), 32);
        }
        assert_eq!(tries, 2);
    }

    #[test]
    fn each_icon_is_loaded_once_and_the_store_stays_small() {
        let (wanted, requests) = channel();
        let mut store = IconStore::new(wanted);
        let items: Vec<Item> = (0..300).map(|i| file(&format!(r"C:\{i}.exe"))).collect();
        store.request(items.iter(), 32);
        store.request(items[290..].iter(), 32);
        assert!(store.slots.len() <= MAX_ICONS);
        assert_eq!(requests.try_iter().count(), 300);
    }

    #[test]
    fn requests_are_answered() {
        let (sender, answers) = channel();
        let mut store = IconStore::start(move |key, _| {
            sender.send(key).ok();
        });
        let item = file(r"C:\a.pdf");
        store.request([&item].into_iter(), 32);
        let answer = answers.recv_timeout(Duration::from_secs(30));
        assert_eq!(answer.unwrap(), key(&item));
    }
}
