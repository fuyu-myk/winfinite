use crate::item::Item;
use iced::widget::image::Handle;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use winfinite_core::matcher::extension;
use winfinite_core::wtf8;
use winfinite_platform::apps::icon_path;
use winfinite_platform::icons::{self, Icon, is_shared_by_type};

const MAX_ICONS: usize = 200;

struct Slot {
    /// `None` while loading, or when `path` has no icon.
    handle: Option<Handle>,
    path: PathBuf,
    is_loading: bool,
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
            if let Some(slot) = self.slots.get_mut(&key) {
                slot.used = self.clock;
                // A file that is gone says nothing about others of its type.
                let is_worth_trying = slot.handle.is_none() && slot.path != path;
                if slot.is_loading || !is_worth_trying {
                    continue;
                }
            }
            let slot = Slot {
                handle: None,
                path: path.clone(),
                is_loading: true,
                used: self.clock,
            };
            self.slots.insert(key.clone(), slot);
            // The thread only ends together with this store.
            self.wanted.send(Wanted { key, path, size }).ok();
        }
        self.evict();
    }

    pub fn loaded(&mut self, key: &str, icon: Option<Icon>) {
        if let Some(slot) = self.slots.get_mut(key) {
            slot.is_loading = false;
            slot.handle = icon.map(|icon| Handle::from_rgba(icon.width, icon.height, icon.pixels));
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
    use std::sync::mpsc;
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
        let (sender, loads) = mpsc::channel();
        let mut store = IconStore::start(move |key, _| {
            sender.send(key).ok();
        });
        let [gone, there] = [file(r"C:\gone.pdf"), file(r"C:\there.pdf")];
        let loads_for = |store: &mut IconStore, item: &Item| {
            store.request([item].into_iter(), 32);
            loads.recv_timeout(Duration::from_millis(200)).is_ok()
        };
        assert!(loads_for(&mut store, &gone));
        store.loaded(&key(&gone), None);
        assert!(!loads_for(&mut store, &gone));
        assert!(loads_for(&mut store, &there));
        let icon = Icon {
            width: 1,
            height: 1,
            pixels: vec![0; 4],
        };
        store.loaded(&key(&there), Some(icon));
        assert!(!loads_for(&mut store, &gone));
        assert!(store.get(&gone).is_some());
    }

    #[test]
    fn each_icon_is_loaded_once_and_the_store_stays_small() {
        let (sender, loaded) = mpsc::channel();
        let mut store = IconStore::start(move |key, _| {
            sender.send(key).ok();
        });
        let items: Vec<Item> = (0..300).map(|i| file(&format!(r"C:\{i}.exe"))).collect();
        store.request(items.iter(), 32);
        store.request(items[290..].iter(), 32);
        assert!(store.slots.len() <= MAX_ICONS);
        let count = std::iter::from_fn(|| loaded.recv_timeout(Duration::from_secs(1)).ok());
        assert_eq!(count.take(300).count(), 300);
        assert!(loaded.try_recv().is_err());
    }
}
