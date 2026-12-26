use crate::rank::MAX_USAGE_BOOST;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const HALF_LIFE_DAYS: f64 = 14.0;
const BOOST_PER_DOUBLING: f64 = 400.0;
const MAX_ENTRIES: usize = 2000;

/// How often and how recently items were opened. Stays on this machine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageHistory {
    entries: HashMap<String, Opened>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Opened {
    /// Decayed open count as of `last`.
    weight: f64,
    /// Unix seconds.
    last: i64,
}

impl Opened {
    fn weight_at(&self, now: i64) -> f64 {
        let days = (now - self.last).max(0) as f64 / 86_400.0;
        self.weight * 0.5f64.powf(days / HALF_LIFE_DAYS)
    }
}

impl UsageHistory {
    /// Records an open. `key` is a path or an app identifier.
    pub fn record(&mut self, key: &str, now: i64) {
        let weight = self.entries.get(key).map_or(0.0, |e| e.weight_at(now)) + 1.0;
        self.entries
            .insert(key.to_owned(), Opened { weight, last: now });
        if self.entries.len() > MAX_ENTRIES {
            self.evict_weakest(now);
        }
    }

    pub fn boost(&self, key: &str, now: i64) -> i32 {
        let weight = self.entries.get(key).map_or(0.0, |e| e.weight_at(now));
        ((1.0 + weight).log2() * BOOST_PER_DOUBLING).min(f64::from(MAX_USAGE_BOOST)) as i32
    }

    /// Keys from most to least used.
    pub fn ranked(&self, now: i64) -> Vec<&str> {
        let mut keys: Vec<_> = self
            .entries
            .iter()
            .map(|(key, opened)| (opened.weight_at(now), key.as_str()))
            .collect();
        keys.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        keys.into_iter().map(|(_, key)| key).collect()
    }

    pub fn forget(&mut self, key: &str) {
        self.entries.remove(key);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn evict_weakest(&mut self, now: i64) {
        let weakest = self
            .entries
            .iter()
            .min_by(|a, b| a.1.weight_at(now).total_cmp(&b.1.weight_at(now)))
            .map(|(key, _)| key.clone());
        if let Some(key) = weakest {
            self.entries.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    #[test]
    fn frequent_and_recent_items_rank_higher() {
        let mut usage = UsageHistory::default();
        usage.record("old", 0);
        usage.record("old", 0);
        usage.record("new", 60 * DAY);
        let now = 60 * DAY;
        assert_eq!(usage.ranked(now), ["new", "old"]);
        assert!(usage.boost("new", now) > usage.boost("old", now));
        assert_eq!(usage.boost("never", now), 0);
        (0..100).for_each(|_| usage.record("new", now));
        assert_eq!(usage.boost("new", now), MAX_USAGE_BOOST);
    }

    #[test]
    fn history_is_bounded_and_clearable() {
        let mut usage = UsageHistory::default();
        for i in 0..MAX_ENTRIES + 10 {
            usage.record(&i.to_string(), i as i64);
        }
        assert_eq!(usage.entries.len(), MAX_ENTRIES);
        usage.clear();
        assert!(usage.ranked(0).is_empty());
    }
}
