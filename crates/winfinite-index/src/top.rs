use std::cmp::Ordering;

/// Keeps the best `limit` items seen, where `Less` means better.
pub(crate) struct Top<T, F> {
    items: Vec<T>,
    limit: usize,
    compare: F,
    /// The worst item that can still enter, once `limit` items were seen.
    bar: Option<T>,
}

impl<T: Copy, F: Fn(&T, &T) -> Ordering> Top<T, F> {
    pub fn new(limit: usize, compare: F) -> Top<T, F> {
        Top {
            items: Vec::new(),
            limit: limit.max(1),
            compare,
            bar: None,
        }
    }

    pub fn push(&mut self, item: T) {
        if let Some(bar) = &self.bar
            && (self.compare)(&item, bar).is_ge()
        {
            return;
        }
        self.items.push(item);
        if self.items.len() >= self.limit * 2 {
            self.prune();
        }
    }

    pub fn merge(mut self, other: Top<T, F>) -> Top<T, F> {
        for item in other.items {
            self.push(item);
        }
        self
    }

    pub fn into_sorted(mut self) -> Vec<T> {
        self.items.sort_unstable_by(&self.compare);
        self.items.truncate(self.limit);
        self.items
    }

    fn prune(&mut self) {
        let (_, &mut bar, _) = self
            .items
            .select_nth_unstable_by(self.limit - 1, &self.compare);
        self.items.truncate(self.limit);
        self.bar = Some(bar);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn matches_a_full_sort(
            a in proptest::collection::vec(any::<u16>(), 0..200),
            b in proptest::collection::vec(any::<u16>(), 0..200),
            limit in 1usize..40,
        ) {
            let collect = |items: &[u16]| {
                let mut top = Top::new(limit, u16::cmp as fn(&u16, &u16) -> Ordering);
                items.iter().for_each(|&item| top.push(item));
                top
            };
            let mut expected = [a.as_slice(), b.as_slice()].concat();
            expected.sort_unstable();
            expected.truncate(limit);
            prop_assert_eq!(collect(&a).merge(collect(&b)).into_sorted(), expected);
        }
    }
}
