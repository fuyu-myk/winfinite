use std::collections::HashMap;

/// Maps extensions to small ids so that filters compare integers.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Extensions {
    names: Vec<Box<[u8]>>,
    ids: HashMap<Box<[u8]>, u16>,
}

pub(crate) const NO_EXTENSION: u16 = 0;
/// The extension didn't fit in the table and must be read from the name.
pub(crate) const OTHER_EXTENSION: u16 = u16::MAX;

const MAX_EXTENSION_BYTES: usize = 16;

impl Extensions {
    pub fn intern(&mut self, ext: Option<&[u8]>) -> u16 {
        let Some(ext) = ext else {
            return NO_EXTENSION;
        };
        if let Some(&id) = self.ids.get(ext) {
            return id;
        }
        let next = self.names.len() + 1;
        if ext.len() > MAX_EXTENSION_BYTES || next >= usize::from(OTHER_EXTENSION) {
            return OTHER_EXTENSION;
        }
        let id = next as u16;
        self.names.push(ext.into());
        self.ids.insert(ext.into(), id);
        id
    }

    pub fn id(&self, ext: &[u8]) -> Option<u16> {
        self.ids.get(ext).copied()
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &[u8]> {
        self.names.iter().map(|name| &**name)
    }

    pub fn from_names(names: impl IntoIterator<Item = Box<[u8]>>) -> Option<Extensions> {
        let mut table = Extensions::default();
        for (i, name) in names.into_iter().enumerate() {
            if usize::from(table.intern(Some(&name))) != i + 1 {
                return None;
            }
        }
        Some(table)
    }
}
