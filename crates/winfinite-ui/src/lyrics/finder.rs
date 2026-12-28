use super::song::Asked;
use super::{Lyrics, folder, online};
use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};
use winfinite_platform::web::{self, Busy};

const MOST_ANSWERS: usize = 50;
/// The service wants a pause between requests. It also spares those for songs that are skipped.
const PAUSE: Duration = Duration::from_millis(300);

/// Where to look. Files come first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sources {
    pub folder: Option<PathBuf>,
    /// Sends the title, the artist, the album and the length over the internet. When this is
    /// switched off, ask once more, so that nothing is sent for the question before.
    pub is_online: bool,
}

type Question = (Asked, Sources);

/// Looks for lyrics on a thread of its own. Only the newest question counts.
pub struct Finder(Sender<Question>);

impl Finder {
    /// Reports for each song that wasn't replaced by a newer one before it was found.
    pub fn start(report: impl Fn(Asked, Option<Lyrics>) + Send + 'static) -> io::Result<Finder> {
        Finder::with(web::get, report)
    }

    fn with(
        get: impl Fn(&str, &str) -> io::Result<Vec<u8>> + Send + 'static,
        report: impl Fn(Asked, Option<Lyrics>) + Send + 'static,
    ) -> io::Result<Finder> {
        let (sender, questions) = channel();
        let worker = Worker {
            get,
            questions,
            newer: None,
            answers: VecDeque::new(),
            busy_until: None,
        };
        thread::Builder::new()
            .name("lyrics".to_owned())
            .spawn(move || worker.run(&report))?;
        Ok(Finder(sender))
    }

    pub fn find(&self, asked: Asked, from: Sources) {
        self.0.send((asked, from)).ok();
    }
}

/// Why there is no answer.
#[derive(Debug)]
enum Stop {
    /// Somebody asked for another song meanwhile, or doesn't want to know any more.
    Outdated,
    /// It may work another time, so this isn't remembered.
    Failed,
}

struct Worker<G> {
    get: G,
    questions: Receiver<Question>,
    newer: Option<Question>,
    /// What the service said, with the newest answers first.
    answers: VecDeque<(Asked, Option<Lyrics>)>,
    busy_until: Option<Instant>,
}

impl<G: Fn(&str, &str) -> io::Result<Vec<u8>>> Worker<G> {
    fn run(mut self, report: &dyn Fn(Asked, Option<Lyrics>)) {
        while let Some((asked, from)) = self.next() {
            let lyrics = match self.look(&asked, &from) {
                Ok(lyrics) => lyrics,
                Err(Stop::Failed) => None,
                Err(Stop::Outdated) => continue,
            };
            if self.go_on_after(Duration::ZERO).is_ok() {
                report(asked, lyrics);
            }
        }
    }

    fn next(&mut self) -> Option<Question> {
        let first = match self.newer.take() {
            Some(question) => question,
            None => self.questions.recv().ok()?,
        };
        Some(self.questions.try_iter().last().unwrap_or(first))
    }

    /// Goes on after this time, unless there is something newer to do.
    fn go_on_after(&mut self, time: Duration) -> Result<(), Stop> {
        match self.questions.recv_timeout(time) {
            Ok(question) => {
                self.newer = Some(question);
                Err(Stop::Outdated)
            }
            Err(RecvTimeoutError::Disconnected) => Err(Stop::Outdated),
            Err(RecvTimeoutError::Timeout) => Ok(()),
        }
    }

    fn look(&mut self, asked: &Asked, from: &Sources) -> Result<Option<Lyrics>, Stop> {
        let mut lyrics = from
            .folder
            .as_deref()
            .and_then(|folder| folder::find(folder, asked));
        if lyrics.is_none() && from.is_online && online::can_ask(asked) {
            lyrics = match self.known(asked) {
                Some(known) => known,
                None => {
                    let found = self.ask(asked)?;
                    self.answers.push_front((asked.clone(), found.clone()));
                    self.answers.truncate(MOST_ANSWERS);
                    found
                }
            };
        }
        Ok(lyrics)
    }

    fn known(&mut self, asked: &Asked) -> Option<Option<Lyrics>> {
        let index = self.answers.iter().position(|(known, _)| known == asked)?;
        let answer = self.answers.remove(index)?;
        let lyrics = answer.1.clone();
        self.answers.push_front(answer);
        Some(lyrics)
    }

    fn ask(&mut self, asked: &Asked) -> Result<Option<Lyrics>, Stop> {
        let broken = |_| Stop::Failed;
        if let Some(page) = self.request(&online::exact_path(asked))? {
            match online::read_exact(&page, asked).map_err(broken)? {
                online::Found::Lyrics(lyrics) => return Ok(Some(lyrics)),
                online::Found::Instrumental => return Ok(None),
                online::Found::Nothing => {}
            }
        }
        let Some(path) = online::similar_path(asked) else {
            return Ok(None);
        };
        match self.request(&path)? {
            Some(page) => online::read_similar(&page, asked).map_err(broken),
            None => Ok(None),
        }
    }

    /// Returns nothing if the service doesn't know the song.
    fn request(&mut self, path: &str) -> Result<Option<Vec<u8>>, Stop> {
        if self.busy_until.is_some_and(|until| Instant::now() < until) {
            return Err(Stop::Failed);
        }
        self.go_on_after(PAUSE)?;
        match (self.get)(online::HOST, path) {
            Ok(page) => Ok(Some(page)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => {
                let busy = e.get_ref().and_then(|e| e.downcast_ref::<Busy>());
                self.busy_until = busy.map(|Busy(time)| Instant::now() + *time);
                Err(Stop::Failed)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    const PATIENCE: Duration = Duration::from_secs(10);
    const ONLINE: Sources = Sources {
        folder: None,
        is_online: true,
    };
    const RECORD: &str =
        r#"{"trackName": "Song", "duration": 100, "syncedLyrics": "[00:01.00]la"}"#;

    type Reports = Receiver<(Asked, Option<Lyrics>)>;
    type Requests = Arc<Mutex<Vec<String>>>;

    /// Answers requests with what `get` says about the path, and remembers them.
    fn finder(
        get: impl Fn(&str) -> io::Result<Vec<u8>> + Send + 'static,
    ) -> (Finder, Reports, Requests) {
        let (sender, reports) = channel();
        let requests = Requests::default();
        let seen = Arc::clone(&requests);
        let get = move |host: &str, path: &str| {
            assert_eq!(host, "lrclib.net");
            seen.lock().unwrap().push(path.to_owned());
            get(path)
        };
        let report = move |asked, lyrics| {
            sender.send((asked, lyrics)).ok();
        };
        (Finder::with(get, report).unwrap(), reports, requests)
    }

    fn song(title: &str) -> Asked {
        Asked {
            title: title.to_owned(),
            artist: "Band".to_owned(),
            album: String::new(),
            length: Duration::from_secs(100),
        }
    }

    fn missing() -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::NotFound.into())
    }

    fn words(reports: &Reports) -> Option<String> {
        let (_, lyrics) = reports.recv_timeout(PATIENCE).unwrap();
        lyrics.map(|lyrics| lyrics.line(0).unwrap().to_owned())
    }

    #[test]
    fn answers_are_remembered() {
        let (finder, reports, requests) = finder(|_| Ok(RECORD.into()));
        for _ in 0..3 {
            finder.find(song("Song"), ONLINE);
            assert_eq!(words(&reports).as_deref(), Some("la"));
        }
        let expected = ["/api/get?track_name=Song&artist_name=Band&duration=100"];
        assert_eq!(*requests.lock().unwrap(), expected);
    }

    #[test]
    fn a_song_that_nobody_knows_is_searched_for_and_remembered() {
        let (finder, reports, requests) = finder(|path| match path.starts_with("/api/search") {
            true => Ok(b"[]".to_vec()),
            false => missing(),
        });
        for _ in 0..2 {
            finder.find(song("Song"), ONLINE);
            assert_eq!(words(&reports), None);
        }
        let expected = [
            "/api/get?track_name=Song&artist_name=Band&duration=100",
            "/api/search?track_name=Song&artist_name=Band",
        ];
        assert_eq!(*requests.lock().unwrap(), expected);
    }

    #[test]
    fn similar_recordings_help_if_there_is_no_exact_one() {
        let (finder, reports, _) = finder(|path| match path.starts_with("/api/search") {
            true => Ok(format!("[{RECORD}]").into()),
            false => Ok(br#"{"duration": 100, "plainLyrics": "la"}"#.to_vec()),
        });
        finder.find(song("Song (Remastered 2011)"), ONLINE);
        assert_eq!(words(&reports).as_deref(), Some("la"));
    }

    #[test]
    fn failures_are_tried_again() {
        let count = Mutex::new(0);
        let (finder, reports, _) = finder(move |_| {
            *count.lock().unwrap() += 1;
            match *count.lock().unwrap() {
                1 => Err(io::ErrorKind::TimedOut.into()),
                2 => Ok(b"<html>".to_vec()),
                _ => Ok(RECORD.into()),
            }
        });
        for expected in [None, None, Some("la")] {
            finder.find(song("Song"), ONLINE);
            assert_eq!(words(&reports).as_deref(), expected);
        }
    }

    #[test]
    fn a_busy_service_is_left_alone() {
        let (finder, reports, requests) = finder(|_| Err(io::Error::other(Busy(PATIENCE))));
        for title in ["One", "Two", "Three"] {
            finder.find(song(title), ONLINE);
            assert_eq!(words(&reports), None);
        }
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn files_come_first_and_nothing_is_sent_without_permission() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("Song.lrc"), "[00:01.00]from a file").unwrap();
        let (finder, reports, requests) = finder(|_| Ok(RECORD.into()));
        let offline = Sources {
            folder: Some(folder.path().to_owned()),
            is_online: false,
        };
        let both = Sources {
            is_online: true,
            ..offline.clone()
        };
        finder.find(song("Song"), both.clone());
        assert_eq!(words(&reports).as_deref(), Some("from a file"));
        finder.find(song("Other"), offline.clone());
        assert_eq!(words(&reports), None);
        assert!(requests.lock().unwrap().is_empty());
        finder.find(song("Other"), both.clone());
        assert_eq!(words(&reports).as_deref(), Some("la"));
        // Even a known answer came from the internet.
        finder.find(song("Other"), offline);
        assert_eq!(words(&reports), None);
        // A file that was added later is found.
        std::fs::write(folder.path().join("Other.lrc"), "[00:01.00]new file").unwrap();
        finder.find(song("Other"), both);
        assert_eq!(words(&reports).as_deref(), Some("new file"));
    }

    #[test]
    fn only_the_newest_question_is_answered() {
        let (finder, reports, requests) = finder(|_| Ok(RECORD.into()));
        for title in ["One", "Two", "Three"] {
            finder.find(song(title), ONLINE);
        }
        assert_eq!(reports.recv_timeout(PATIENCE).unwrap().0, song("Three"));
        assert_eq!(requests.lock().unwrap().len(), 1);
        finder.find(song("Four"), ONLINE);
        drop(finder);
        assert!(reports.recv_timeout(PATIENCE).is_err(), "nobody listens");
    }

    #[test]
    fn failures_of_older_questions_are_not_reported() {
        let (asked, requests) = channel();
        let (answer, answers) = channel::<()>();
        let (finder, reports, _) = finder(move |path| {
            asked.send(()).unwrap();
            if path.contains("One") {
                answers.recv_timeout(PATIENCE).unwrap();
                return Err(io::ErrorKind::TimedOut.into());
            }
            Ok(RECORD.into())
        });
        finder.find(song("One"), ONLINE);
        requests.recv_timeout(PATIENCE).unwrap();
        finder.find(song("Two"), ONLINE);
        answer.send(()).unwrap();
        assert_eq!(reports.recv_timeout(PATIENCE).unwrap().0, song("Two"));
    }

    #[test]
    fn switching_the_internet_off_stops_a_question() {
        let (finder, reports, requests) = finder(|_| missing());
        finder.find(song("One"), ONLINE);
        std::thread::sleep(PAUSE / 3);
        let offline = Sources {
            is_online: false,
            ..ONLINE
        };
        finder.find(song("One"), offline);
        assert_eq!(words(&reports), None);
        assert!(reports.recv_timeout(2 * PAUSE).is_err());
        assert!(requests.lock().unwrap().is_empty());
    }

    #[test]
    fn only_the_last_answers_are_kept() {
        let (_sender, questions) = channel();
        let mut worker = Worker {
            get: |_: &str, _: &str| missing(),
            questions,
            newer: None,
            answers: (0..MOST_ANSWERS)
                .map(|index| (song(&index.to_string()), None))
                .collect(),
            busy_until: None,
        };
        let last = song(&(MOST_ANSWERS - 1).to_string());
        assert_eq!(worker.known(&last), Some(None));
        assert_eq!(worker.look(&song("New"), &ONLINE).unwrap(), None);
        assert_eq!(worker.answers.len(), MOST_ANSWERS);
        assert!(worker.known(&last).is_some());
        assert!(worker.known(&song("48")).is_none());
    }
}
