use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use winfinite_core::matcher::TextMatcher;
use winfinite_core::usage::UsageHistory;
use winfinite_core::{Filter, Kind, Query, SearchHit, Sort, fold, rank};
use winfinite_platform::apps::App;
use winfinite_platform::shell::{Action, can_run_as_administrator};

/// One row in the result list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    App(App),
    File(SearchHit),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open,
    Reveal,
    CopyPath,
    Terminal,
    RunAsAdministrator,
}

impl Command {
    pub fn label(self) -> &'static str {
        match self {
            Command::Open => "Open",
            Command::Reveal => "Show in Explorer",
            Command::CopyPath => "Copy path",
            Command::Terminal => "Terminal here",
            Command::RunAsAdministrator => "Run as administrator",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Command::Open => "Enter",
            Command::Reveal => "Ctrl+Enter",
            Command::CopyPath => "Ctrl+C",
            Command::Terminal => "Ctrl+T",
            Command::RunAsAdministrator => "Ctrl+Shift+Enter",
        }
    }
}

const APP_KEY: &str = "app:";

impl Item {
    /// Identifies the item in the history of opened things. Folders end with a separator.
    pub fn key(&self) -> String {
        match self {
            Item::App(app) => format!("{APP_KEY}{}", app.id),
            Item::File(hit) if hit.is_dir => {
                format!("{}{MAIN_SEPARATOR}", hit.path.to_string_lossy())
            }
            Item::File(hit) => hit.path.to_string_lossy().into_owned(),
        }
    }

    pub fn name(&self) -> String {
        match self {
            Item::App(app) => app.name.clone(),
            Item::File(hit) => split(&hit.path).1,
        }
    }

    pub fn folder(&self) -> Option<String> {
        match self {
            Item::App(_) => None,
            Item::File(hit) => Some(split(&hit.path).0),
        }
    }

    pub fn commands(&self) -> Vec<Command> {
        match self {
            Item::App(_) => vec![Command::Open],
            Item::File(hit) => {
                let mut commands = vec![
                    Command::Open,
                    Command::Reveal,
                    Command::CopyPath,
                    Command::Terminal,
                ];
                if !hit.is_dir && can_run_as_administrator(&hit.path) {
                    commands.push(Command::RunAsAdministrator);
                }
                commands
            }
        }
    }

    /// `None` for commands that don't go through the shell or don't fit the item.
    pub fn action(&self, command: Command) -> Option<Action> {
        if !self.commands().contains(&command) {
            return None;
        }
        match (self, command) {
            (Item::App(app), _) => Some(Action::LaunchApp(app.id.clone())),
            (Item::File(hit), Command::Open) => Some(Action::Open(hit.path.clone())),
            (Item::File(hit), Command::Reveal) => Some(Action::Reveal(hit.path.clone())),
            (Item::File(hit), Command::Terminal) => Some(Action::Terminal(folder_of(hit))),
            (Item::File(hit), Command::RunAsAdministrator) => {
                Some(Action::RunAsAdministrator(hit.path.clone()))
            }
            (Item::File(_), Command::CopyPath) => None,
        }
    }
}

fn folder_of(hit: &SearchHit) -> PathBuf {
    match hit.path.parent() {
        Some(parent) if !hit.is_dir => parent.to_owned(),
        _ => hit.path.clone(),
    }
}

fn split(path: &Path) -> (String, String) {
    let text = path.to_string_lossy();
    let trimmed = text.trim_end_matches(['\\', '/']);
    match trimmed.rfind(['\\', '/']) {
        Some(at) => (trimmed[..at].to_owned(), trimmed[at + 1..].to_owned()),
        None => (String::new(), text.into_owned()),
    }
}

/// What ranking needs besides the results themselves.
pub struct Ranking<'a> {
    pub apps: &'a [App],
    pub usage: &'a UsageHistory,
    pub now: i64,
}

/// Mixes apps into file results. Files keep the backend's order when nothing else decides.
pub fn merge(query: &Query, hits: &[SearchHit], sort: Sort, ranking: &Ranking<'_>) -> Vec<Item> {
    let matcher = TextMatcher::new(query);
    let mut found: Vec<(i32, Item)> = Vec::new();
    if wants_apps(query) {
        found.extend(ranking.apps.iter().filter_map(|app| {
            let score = rank::score_name(&matcher, &fold::fold(app.name.as_bytes()))?;
            Some((score + rank::APP_BONUS, Item::App(app.clone())))
        }));
    }
    found.extend(hits.iter().map(|hit| {
        let score = rank::score_path(&matcher, &hit.path).unwrap_or(i32::MIN / 2);
        (score, Item::File(hit.clone()))
    }));
    if sort == Sort::Relevance && query.has_text() {
        for (score, item) in &mut found {
            *score = score.saturating_add(ranking.usage.boost(&item.key(), ranking.now));
        }
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    }
    found.into_iter().map(|(_, item)| item).collect()
}

/// Apps have no size, date or folder, so any filter except `kind:app` rules them out.
fn wants_apps(query: &Query) -> bool {
    query.has_text()
        && query.filters().all(|(filter, negated)| {
            !negated && matches!(filter, Filter::Kind(kinds) if kinds.contains(&Kind::App))
        })
}

/// The most used items, shown before anything is typed. Files may be gone by now.
pub fn recent(ranking: &Ranking<'_>, limit: usize) -> Vec<Item> {
    let to_item = |key: &str| match key.strip_prefix(APP_KEY) {
        Some(id) => {
            let app = ranking.apps.iter().find(|app| app.id == id)?;
            Some(Item::App(app.clone()))
        }
        None => Some(Item::File(SearchHit {
            path: PathBuf::from(key.strip_suffix(MAIN_SEPARATOR).unwrap_or(key)),
            is_dir: key.ends_with(MAIN_SEPARATOR),
            size: None,
            modified: None,
        })),
    };
    let ranked = ranking.usage.ranked(ranking.now);
    ranked.into_iter().filter_map(to_item).take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use winfinite_core::{ParseContext, parse};

    fn query(text: &str) -> Query {
        let context = ParseContext {
            now: &jiff::Zoned::now(),
            folders: &|_| None,
            fold_kana: false,
        };
        parse(text, &context).query
    }

    fn file(path: &str) -> SearchHit {
        SearchHit {
            path: PathBuf::from(path),
            is_dir: false,
            size: Some(1),
            modified: None,
        }
    }

    fn app(name: &str) -> App {
        App {
            name: name.to_owned(),
            id: format!("id of {name}"),
        }
    }

    fn names(items: &[Item]) -> Vec<String> {
        items.iter().map(Item::name).collect()
    }

    #[test]
    fn apps_come_first_when_the_match_is_equally_good() {
        let apps = [app("Notepad"), app("Calculator")];
        let usage = UsageHistory::default();
        let ranking = Ranking {
            apps: &apps,
            usage: &usage,
            now: 0,
        };
        let hits = [file(r"C:\notepad"), file(r"C:\my notepad list.txt")];
        let merge = |text: &str, sort| names(&merge(&query(text), &hits, sort, &ranking));
        let mixed = ["Notepad", "notepad", "my notepad list.txt"];
        assert_eq!(merge("notepad", Sort::Relevance), mixed);
        assert_eq!(merge("notepad ext:txt", Sort::Relevance), mixed[1..]);
        assert_eq!(merge("notepad kind:app", Sort::Relevance), mixed);
        assert_eq!(merge("notepad -kind:app", Sort::Relevance), mixed[1..]);
    }

    #[test]
    fn things_opened_before_move_up() {
        let mut usage = UsageHistory::default();
        let often = file(r"C:\a\report two.txt");
        for _ in 0..8 {
            usage.record(&Item::File(often.clone()).key(), 100);
        }
        usage.record(&Item::App(app("Gone")).key(), 100);
        let ranking = Ranking {
            apps: &[],
            usage: &usage,
            now: 100,
        };
        let hits = [file(r"C:\a\report one.txt"), often];
        let by = |sort| names(&merge(&query("report"), &hits, sort, &ranking));
        assert_eq!(by(Sort::Relevance), ["report two.txt", "report one.txt"]);
        assert_eq!(by(Sort::Name), ["report one.txt", "report two.txt"]);
        assert_eq!(names(&recent(&ranking, 5)), ["report two.txt"]);
    }

    #[test]
    fn folders_opened_before_are_still_folders() {
        let folder = Item::File(SearchHit {
            is_dir: true,
            size: None,
            ..file("projects")
        });
        let mut usage = UsageHistory::default();
        usage.record(&folder.key(), 0);
        let ranking = Ranking {
            apps: &[],
            usage: &usage,
            now: 0,
        };
        assert_eq!(recent(&ranking, 5), [folder]);
    }

    #[test]
    fn commands_fit_the_item() {
        let program = Item::File(file(r"C:\tools\setup.exe"));
        assert!(program.commands().contains(&Command::RunAsAdministrator));
        assert_eq!(program.folder().unwrap(), r"C:\tools");
        let text = Item::File(file(r"C:\notes.txt"));
        assert_eq!(text.action(Command::RunAsAdministrator), None);
        assert_eq!(
            text.action(Command::Open),
            Some(Action::Open(PathBuf::from(r"C:\notes.txt")))
        );
        let launched = Item::App(app("Notepad"));
        assert_eq!(launched.action(Command::Reveal), None);
        assert_eq!(
            launched.action(Command::Open),
            Some(Action::LaunchApp("id of Notepad".to_owned()))
        );
        assert_eq!(Item::File(file(r"D:\")).name(), r"D:\");
    }
}
