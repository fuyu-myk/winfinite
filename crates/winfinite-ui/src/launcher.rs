//! What the launcher shows, without any drawing or input handling.

use crate::chips::{Chip, chips};
use crate::item::{Item, Ranking, merge, recent};
use jiff::Zoned;
use winfinite_core::{
    BackendStatus, Capabilities, FolderResolver, ParseContext, Parsed, SearchHit, SearchRequest,
    SearchResponse, Sort, parse, refine,
};

/// How many files to ask for. More would only be reached by scrolling for a long time.
const MAX_FILES: usize = 100;
const MAX_RECENT: usize = 5;

/// What stays the same between two keystrokes.
pub struct Context<'a> {
    pub ranking: Ranking<'a>,
    pub folders: &'a dyn FolderResolver,
    pub fold_kana: bool,
}

pub struct Launcher {
    text: String,
    parsed: Parsed,
    /// What was chosen, even while the backend can't do it.
    sort: Sort,
    generation: u64,
    is_waiting: bool,
    hits: Vec<SearchHit>,
    items: Vec<Item>,
    selected: usize,
    /// The first row in view.
    first: usize,
    status: BackendStatus,
    capabilities: Capabilities,
    /// About something other than the search. Goes away with the next letter.
    error: Option<String>,
    search_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Escape {
    Cleared,
    Close,
}

impl Launcher {
    pub fn new(capabilities: Capabilities) -> Launcher {
        Launcher {
            text: String::new(),
            parsed: Parsed {
                query: Default::default(),
                hints: Vec::new(),
            },
            sort: Sort::default(),
            generation: 0,
            is_waiting: false,
            hits: Vec::new(),
            items: Vec::new(),
            selected: 0,
            first: 0,
            status: BackendStatus::Starting,
            capabilities,
            error: None,
            search_error: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn sort(&self) -> Sort {
        if self.capabilities.sorts.contains(&self.sort) {
            self.sort
        } else {
            Sort::default()
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn first(&self) -> usize {
        self.first
    }

    pub fn current(&self) -> Option<&Item> {
        self.items.get(self.selected)
    }

    pub fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// Returns what to ask again if this changes the order of the results.
    pub fn set_capabilities(
        &mut self,
        capabilities: Capabilities,
        context: &Context<'_>,
    ) -> Option<SearchRequest> {
        let before = self.sort();
        self.capabilities = capabilities;
        if self.sort() == before {
            return None;
        }
        self.search(self.text.clone(), context)
    }

    pub fn chips(&self) -> Vec<Chip> {
        if self.text.trim().is_empty() {
            return Vec::new();
        }
        chips(&self.text, &self.parsed, self.capabilities.filters)
    }

    /// Changes the search and returns what to ask the backend. Until it answers, the files that
    /// still match stay visible.
    pub fn search(&mut self, text: String, context: &Context<'_>) -> Option<SearchRequest> {
        self.text = text;
        self.parsed = parse(
            &self.text,
            &ParseContext {
                now: &Zoned::now(),
                folders: context.folders,
                fold_kana: context.fold_kana,
            },
        );
        self.generation += 1;
        self.error = None;
        self.search_error = None;
        self.is_waiting = !self.parsed.query.is_empty();
        let known = std::mem::take(&mut self.hits);
        if self.is_waiting {
            self.hits = refine(&self.parsed.query, known, self.sort(), MAX_FILES).0;
        }
        self.arrange(context);
        self.select(0, 1);
        self.request()
    }

    pub fn set_sort(&mut self, sort: Sort, context: &Context<'_>) -> Option<SearchRequest> {
        self.sort = sort;
        self.search(self.text.clone(), context)
    }

    fn request(&self) -> Option<SearchRequest> {
        self.is_waiting.then(|| SearchRequest {
            generation: self.generation,
            query: self.parsed.query.clone(),
            sort: self.sort(),
            limit: MAX_FILES,
        })
    }

    /// Takes a backend's answer. Returns whether it belongs to the current search.
    pub fn receive(
        &mut self,
        response: SearchResponse,
        context: &Context<'_>,
        visible: usize,
    ) -> bool {
        if response.generation != self.generation {
            return false;
        }
        self.is_waiting = false;
        self.search_error = None;
        if response.hits != self.hits {
            self.hits = response.hits;
            self.refresh(context, visible);
        }
        true
    }

    /// Shows changed files, apps or history. Someone who already moved to a row or scrolled stays
    /// there.
    pub fn refresh(&mut self, context: &Context<'_>, visible: usize) {
        let before = self.selected;
        let chosen = self.current().filter(|_| before > 0).map(Item::key);
        self.arrange(context);
        let kept = chosen.and_then(|key| self.items.iter().position(|item| item.key() == key));
        let first = match kept {
            Some(row) => (self.first + row).saturating_sub(before),
            None if before > 0 => 0,
            None => self.first,
        };
        self.first = first.min(self.items.len().saturating_sub(visible));
        self.selected = kept.unwrap_or(0);
    }

    pub fn fail(&mut self, generation: u64, message: String) {
        if generation == self.generation {
            self.is_waiting = false;
            self.search_error = Some(message);
        }
    }

    pub fn show_error(&mut self, message: String) {
        self.error = Some(message);
    }

    pub fn set_status(&mut self, status: BackendStatus) {
        self.status = status;
    }

    fn arrange(&mut self, context: &Context<'_>) {
        self.items = if self.text.trim().is_empty() {
            recent(&context.ranking, MAX_RECENT)
        } else {
            merge(
                &self.parsed.query,
                &self.hits,
                self.sort(),
                &context.ranking,
            )
        };
    }

    /// Empties everything and frees the results.
    pub fn reset(&mut self) {
        *self = Launcher {
            generation: self.generation + 1,
            sort: self.sort,
            status: self.status.clone(),
            ..Launcher::new(self.capabilities)
        };
    }

    /// Selects a row and scrolls as little as possible to keep it in view.
    pub fn select(&mut self, index: usize, visible: usize) {
        self.selected = index.min(self.items.len().saturating_sub(1));
        let last_start = self.selected;
        let first_start = (self.selected + 1).saturating_sub(visible.max(1));
        self.first = self.first.clamp(first_start, last_start);
    }

    /// Moves the selection, wrapping around at both ends.
    pub fn step(&mut self, down: bool, visible: usize) {
        let count = self.items.len();
        if count > 0 {
            let next = if down {
                self.selected + 1
            } else {
                self.selected + count - 1
            };
            self.select(next % count, visible);
        }
    }

    /// Moves by a page, stopping at the ends.
    pub fn page(&mut self, down: bool, visible: usize) {
        let next = if down {
            self.selected + visible
        } else {
            self.selected.saturating_sub(visible)
        };
        self.select(next, visible);
    }

    /// Follows scrolling with the mouse wheel.
    pub fn scrolled_to(&mut self, first: usize) {
        self.first = first;
    }

    pub fn escape(&self) -> Escape {
        if self.text.is_empty() {
            Escape::Close
        } else {
            Escape::Cleared
        }
    }

    /// The one thing most worth saying below the results.
    pub fn note(&self) -> Option<Note> {
        let plain = |text: &str| {
            Some(Note {
                text: text.to_owned(),
                is_error: false,
            })
        };
        if let Some(error) = self.error.as_ref().or(self.search_error.as_ref()) {
            return Some(Note {
                text: error.clone(),
                is_error: true,
            });
        }
        if self.text.trim().is_empty() {
            return None;
        }
        if let Some(hint) = self.parsed.hints.first() {
            return plain(&hint.kind.to_string());
        }
        match &self.status {
            BackendStatus::Unavailable { reason } => Some(Note {
                text: reason.clone(),
                is_error: true,
            }),
            BackendStatus::Starting => plain("Starting file search"),
            BackendStatus::CatchingUp => plain("Catching up with recent changes to files"),
            BackendStatus::Indexing { percent } => {
                let done = percent.map(|percent| format!(": {percent} % done"));
                plain(&format!(
                    "Reading file names for the first time{}",
                    done.unwrap_or_default()
                ))
            }
            BackendStatus::Ready if self.items.is_empty() && !self.is_waiting => {
                plain("Nothing found")
            }
            BackendStatus::Ready => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use winfinite_core::usage::UsageHistory;
    use winfinite_platform::apps::App;

    struct Fixture {
        apps: Vec<App>,
        usage: UsageHistory,
    }

    impl Fixture {
        fn new() -> Fixture {
            Fixture {
                apps: vec![App {
                    name: "Report Builder".to_owned(),
                    id: "builder".to_owned(),
                }],
                usage: UsageHistory::default(),
            }
        }

        fn context(&self) -> Context<'_> {
            Context {
                ranking: Ranking {
                    apps: &self.apps,
                    usage: &self.usage,
                    now: 1000,
                },
                folders: &|_| None,
                fold_kana: false,
            }
        }
    }

    fn response(request: &SearchRequest, names: &[&str]) -> SearchResponse {
        let hit = |name: &&str| SearchHit {
            path: PathBuf::from(format!(r"C:\files\{name}")),
            is_dir: false,
            size: Some(1),
            modified: None,
        };
        SearchResponse {
            generation: request.generation,
            hits: names.iter().map(hit).collect(),
            truncated: false,
        }
    }

    fn names(launcher: &Launcher) -> Vec<String> {
        launcher.items().iter().map(Item::name).collect()
    }

    #[test]
    fn fast_typing_never_shows_outdated_results() {
        let fixture = Fixture::new();
        let context = fixture.context();
        let mut launcher = Launcher::new(Capabilities::ALL);
        let first = launcher.search("rep".to_owned(), &context).unwrap();
        assert_eq!(names(&launcher), ["Report Builder"]);
        let files = ["report.txt", "reply.txt"];
        assert!(launcher.receive(response(&first, &files), &context, 4));
        assert_eq!(launcher.items().len(), 3);

        let second = launcher.search("report".to_owned(), &context).unwrap();
        assert_eq!(names(&launcher), ["report.txt", "Report Builder"]);
        assert!(!launcher.receive(response(&first, &files), &context, 4));
        assert_eq!(launcher.items().len(), 2);
        launcher.fail(first.generation, "late".to_owned());
        assert!(launcher.receive(response(&second, &["report.txt", "a report"]), &context, 4));
        assert_eq!(launcher.items().len(), 3);
        assert_eq!(launcher.search(String::new(), &context), None);
        assert!(launcher.items().is_empty());
    }

    #[test]
    fn a_chosen_row_survives_new_results() {
        let fixture = Fixture::new();
        let context = fixture.context();
        let mut launcher = Launcher::new(Capabilities::ALL);
        let request = launcher.search("file".to_owned(), &context).unwrap();
        launcher.receive(response(&request, &["file 1", "file 2"]), &context, 4);
        launcher.step(true, 8);
        let files = ["file 0", "file 1", "file 2"];
        launcher.receive(response(&request, &files), &context, 4);
        assert_eq!(launcher.current().unwrap().name(), "file 2");
        launcher.select(0, 8);
        launcher.receive(response(&request, &["file 9", "file 0"]), &context, 4);
        assert_eq!(launcher.selected(), 0);
    }

    #[test]
    fn late_news_moves_neither_the_selection_nor_the_list() {
        let mut fixture = Fixture::new();
        let mut launcher = Launcher::new(Capabilities::ALL);
        let files: Vec<String> = (0..20).map(|i| format!("report {i:02}")).collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        let request = launcher.search("report".to_owned(), &fixture.context());
        let request = request.unwrap();
        launcher.receive(response(&request, &files), &fixture.context(), 4);
        launcher.scrolled_to(6);
        launcher.receive(response(&request, &files), &fixture.context(), 4);
        assert_eq!((launcher.selected(), launcher.first()), (0, 6));

        launcher.select(8, 4);
        let chosen = launcher.current().cloned();
        let (row, first) = (launcher.selected(), launcher.first());
        fixture.apps.push(App {
            name: "Report".to_owned(),
            id: "new".to_owned(),
        });
        launcher.show_error("It broke".to_owned());
        launcher.refresh(&fixture.context(), 4);
        assert_eq!(launcher.current().cloned(), chosen);
        assert_eq!(
            (launcher.selected(), launcher.first()),
            (row + 1, first + 1)
        );
        assert!(launcher.note().unwrap().is_error);
    }

    #[test]
    fn a_shorter_list_is_never_scrolled_past_its_end() {
        let fixture = Fixture::new();
        let context = fixture.context();
        let mut launcher = Launcher::new(Capabilities::ALL);
        let files: Vec<String> = (0..20).map(|i| format!("file {i:02}")).collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        for row in [0, 1] {
            let request = launcher.search("file".to_owned(), &context).unwrap();
            launcher.receive(response(&request, &files), &context, 4);
            launcher.select(row, 4);
            launcher.scrolled_to(15);
            launcher.receive(response(&request, &files[..6]), &context, 4);
            assert_eq!((launcher.selected(), launcher.first()), (row, 2));
            launcher.scrolled_to(2);
            launcher.receive(response(&request, &files[..2]), &context, 4);
            assert_eq!((launcher.selected(), launcher.first()), (row, 0));
        }
    }

    #[test]
    fn results_that_keep_coming_leave_other_errors_alone() {
        let fixture = Fixture::new();
        let context = fixture.context();
        let mut launcher = Launcher::new(Capabilities::ALL);
        let request = launcher.search("file".to_owned(), &context).unwrap();
        launcher.fail(request.generation, "too slow".to_owned());
        assert_eq!(launcher.note().unwrap().text, "too slow");
        launcher.receive(response(&request, &["file"]), &context, 4);
        assert!(launcher.note().is_none_or(|note| !note.is_error));
        launcher.show_error("didn't open".to_owned());
        launcher.receive(response(&request, &["file", "file 2"]), &context, 4);
        assert_eq!(launcher.note().unwrap().text, "didn't open");
        launcher.search("file 2".to_owned(), &context);
        assert!(launcher.note().is_none_or(|note| !note.is_error));
    }

    #[test]
    fn the_chosen_order_comes_back_with_the_backend() {
        let fixture = Fixture::new();
        let context = fixture.context();
        let mut launcher = Launcher::new(Capabilities::ALL);
        launcher.search("file".to_owned(), &context);
        launcher.set_sort(Sort::Modified, &context);
        let less = Capabilities {
            sorts: &[Sort::Relevance],
            ..Capabilities::ALL
        };
        let again = launcher.set_capabilities(less, &context).unwrap();
        assert_eq!(
            (again.sort, launcher.sort()),
            (Sort::Relevance, Sort::Relevance)
        );
        assert_eq!(launcher.set_capabilities(less, &context), None);
        let again = launcher.set_capabilities(Capabilities::ALL, &context);
        assert_eq!(again.unwrap().sort, Sort::Modified);
    }

    #[test]
    fn the_selection_stays_in_view_and_wraps() {
        let fixture = Fixture::new();
        let context = fixture.context();
        let mut launcher = Launcher::new(Capabilities::ALL);
        launcher.step(true, 3);
        let request = launcher.search("f".to_owned(), &context).unwrap();
        let files: Vec<String> = (0..10).map(|i| format!("f{i}")).collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        launcher.receive(response(&request, &files), &context, 4);
        let mut seen = Vec::new();
        for _ in 0..4 {
            launcher.step(true, 3);
            seen.push((launcher.selected(), launcher.first()));
        }
        assert_eq!(seen, [(1, 0), (2, 0), (3, 1), (4, 2)]);
        launcher.step(false, 3);
        assert_eq!((launcher.selected(), launcher.first()), (3, 2));
        launcher.page(true, 3);
        launcher.page(true, 3);
        assert_eq!((launcher.selected(), launcher.first()), (9, 7));
        launcher.step(true, 3);
        assert_eq!((launcher.selected(), launcher.first()), (0, 0));
        launcher.step(false, 3);
        assert_eq!((launcher.selected(), launcher.first()), (9, 7));
    }

    #[test]
    fn escape_clears_before_it_closes() {
        let fixture = Fixture::new();
        let mut launcher = Launcher::new(Capabilities::ALL);
        launcher.search("a".to_owned(), &fixture.context());
        assert_eq!(launcher.escape(), Escape::Cleared);
        launcher.reset();
        assert_eq!(launcher.escape(), Escape::Close);
    }

    #[test]
    fn every_state_is_explained() {
        let fixture = Fixture {
            apps: Vec::new(),
            ..Fixture::new()
        };
        let context = fixture.context();
        let mut launcher = Launcher::new(Capabilities::ALL);
        assert_eq!(launcher.note(), None);
        let request = launcher.search("zzz".to_owned(), &context).unwrap();
        let text = |launcher: &Launcher| launcher.note().map(|note| note.text);
        assert_eq!(text(&launcher).unwrap(), "Starting file search");
        launcher.set_status(BackendStatus::Indexing { percent: Some(45) });
        assert!(text(&launcher).unwrap().contains("45 %"));
        launcher.set_status(BackendStatus::Ready);
        assert_eq!(text(&launcher), None);
        launcher.receive(response(&request, &[]), &context, 4);
        assert_eq!(text(&launcher).unwrap(), "Nothing found");
        launcher.search("size:big".to_owned(), &context);
        assert!(text(&launcher).unwrap().starts_with("Sizes look like"));
        launcher.show_error("It broke".to_owned());
        assert!(launcher.note().unwrap().is_error);
    }
}
