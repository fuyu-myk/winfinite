use crate::index::{Index, MAX_FOLDED_GROWTH};

const MIN_GROWTH: usize = 1024;

impl Index {
    pub(crate) fn reserve(&mut self, entries: usize, name_bytes: usize, folded_bytes: usize) {
        self.names.reserve_exact(name_bytes);
        self.folded.reserve_exact(folded_bytes);
        self.name_start.reserve_exact(entries);
        self.folded_start.reserve_exact(entries);
        self.record.reserve_exact(entries);
        self.sequence.reserve_exact(entries);
        self.parent.reserve_exact(entries);
        self.parent_sequence.reserve_exact(entries);
        self.flags.reserve_exact(entries);
        self.ext.reserve_exact(entries);
        self.size.reserve_exact(entries);
        self.modified.reserve_exact(entries);
    }

    /// Prepares for one more entry.
    pub(crate) fn make_room(&mut self, record: usize, name_bytes: usize) {
        let records = (record + 1).saturating_sub(self.by_record.len());
        room(&mut self.by_record, records);
        room(&mut self.names, name_bytes);
        room(&mut self.folded, name_bytes * MAX_FOLDED_GROWTH + 1);
        room(&mut self.name_start, 1);
        room(&mut self.folded_start, 1);
        room(&mut self.record, 1);
        room(&mut self.sequence, 1);
        room(&mut self.parent, 1);
        room(&mut self.parent_sequence, 1);
        room(&mut self.flags, 1);
        room(&mut self.ext, 1);
        room(&mut self.size, 1);
        room(&mut self.modified, 1);
    }

    pub fn shrink_to_fit(&mut self) {
        self.names.shrink_to_fit();
        self.folded.shrink_to_fit();
        self.name_start.shrink_to_fit();
        self.folded_start.shrink_to_fit();
        self.record.shrink_to_fit();
        self.sequence.shrink_to_fit();
        self.parent.shrink_to_fit();
        self.parent_sequence.shrink_to_fit();
        self.flags.shrink_to_fit();
        self.ext.shrink_to_fit();
        self.size.shrink_to_fit();
        self.modified.shrink_to_fit();
        self.by_record.shrink_to_fit();
    }

    pub fn heap_bytes(&self) -> usize {
        self.names.capacity()
            + self.folded.capacity()
            + 4 * (self.name_start.capacity()
                + self.folded_start.capacity()
                + self.record.capacity()
                + self.parent.capacity()
                + self.modified.capacity()
                + self.by_record.capacity())
            + 2 * (self.sequence.capacity() + self.parent_sequence.capacity() + self.ext.capacity())
            + self.flags.capacity()
            + 8 * self.size.capacity()
    }
}

/// Grows by a sixteenth. Doubling would leave up to half of a large index unused.
fn room<T>(list: &mut Vec<T>, extra: usize) {
    if list.capacity() - list.len() < extra {
        list.reserve_exact(extra.max(list.len() / 16).max(MIN_GROWTH));
    }
}

#[cfg(test)]
mod tests {
    use crate::synthetic::{generate, records};

    #[test]
    fn a_changed_index_stays_small() {
        let mut index = generate(50_000, 1);
        index.shrink_to_fit();
        let before = index.heap_bytes();
        for file in records(60_000, 1).skip(50_000).take(500) {
            index.upsert(&file).unwrap();
        }
        let after = index.heap_bytes();
        assert!(after < before * 5 / 4, "{before} grew to {after}");
    }
}
