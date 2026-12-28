use super::Tab;
use super::timer::Timer;
use std::time::{Duration, Instant};
use winfinite_platform::media::Track;

/// Paused music leaves the island after this long.
const PAUSED: Duration = Duration::from_secs(120);
/// A finished timer or a reminder shows above other programs for this long.
const ALERT: Duration = Duration::from_secs(12);
/// A new notification stays on the pill for this long.
const NEWS: Duration = Duration::from_secs(6);
/// The shelf stays open after files were dropped on it for this long.
const DROPPED: Duration = Duration::from_secs(3);
/// The end of a drag can be reported before the files arrive.
const LATE: Duration = Duration::from_millis(400);

/// Something that goes on for a while and can be watched on the island.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Music,
    Timer,
    Reminder,
    Notice,
}

impl Activity {
    pub const ALL: [Activity; 4] = [
        Activity::Notice,
        Activity::Reminder,
        Activity::Music,
        Activity::Timer,
    ];

    pub fn tab(self) -> Tab {
        match self {
            Activity::Music => Tab::Music,
            Activity::Timer => Tab::Timer,
            Activity::Reminder => Tab::Reminders,
            Activity::Notice => Tab::Notifications,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Face {
    #[default]
    Pill,
    Open(Tab),
    Search,
}

/// What is in front of everything else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Front {
    #[default]
    Desktop,
    App,
}

/// Things on the screen that change by themselves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shown {
    pub clock: bool,
    pub timer: bool,
    /// How far the music is.
    pub track: bool,
    pub bars: bool,
}

impl Shown {
    #[must_use]
    pub fn and(self, other: Shown) -> Shown {
        Shown {
            clock: self.clock || other.clock,
            timer: self.timer || other.timer,
            track: self.track || other.track,
            bars: self.bars || other.bars,
        }
    }
}

/// Whether the shelf was opened for files that someone drags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Offer {
    #[default]
    None,
    Open,
    /// Nothing is dragged any more, and it closes at this time.
    Until(Instant),
}

/// Decides what the island shows. Drawing and Windows are left to others.
#[derive(Debug, Default)]
pub struct Island {
    face: Face,
    front: Front,
    track: Option<Track>,
    paused: Option<Instant>,
    timer: Timer,
    /// The last one that was due, until someone looks at it.
    reminder: Option<String>,
    notice: Option<(String, Instant)>,
    /// What may show above other programs, and since when.
    alert: Option<(Activity, Instant)>,
    offer: Offer,
    /// Chosen by the user while more than one is going on.
    preferred: Option<Activity>,
    hidden: Vec<Activity>,
}

impl Island {
    pub fn face(&self) -> Face {
        self.face
    }

    pub fn track(&self) -> Option<&Track> {
        self.track.as_ref()
    }

    pub fn timer(&self) -> &Timer {
        &self.timer
    }

    pub fn reminder(&self) -> Option<&str> {
        self.reminder.as_deref()
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|(text, _)| text.as_str())
    }

    pub fn front(&self) -> Front {
        self.front
    }

    /// It belongs to the desktop, and leaves while a program is in front.
    pub fn is_visible(&self) -> bool {
        self.front == Front::Desktop || self.face != Face::Pill || self.alert.is_some()
    }

    /// The most important activity first.
    pub fn activities(&self, now: Instant) -> Vec<Activity> {
        let mut shown: Vec<Activity> = Activity::ALL
            .into_iter()
            .filter(|activity| self.is_going_on(*activity, now))
            .filter(|activity| !self.hidden.contains(activity))
            .collect();
        shown.sort_by_key(|activity| {
            let is_alert = self.alert.is_some_and(|(alert, _)| alert == *activity);
            let is_news = *activity == Activity::Notice;
            (!is_alert, !is_news, Some(*activity) != self.preferred)
        });
        shown
    }

    fn is_going_on(&self, activity: Activity, now: Instant) -> bool {
        match activity {
            Activity::Music => {
                let is_recent = |paused: Instant| now.saturating_duration_since(paused) < PAUSED;
                self.track.is_some() && self.paused.is_none_or(is_recent)
            }
            Activity::Timer => self.timer.is_active(),
            Activity::Reminder => self.reminder.is_some(),
            Activity::Notice => self.notice.is_some(),
        }
    }

    pub fn set_front(&mut self, front: Front) {
        self.front = front;
        if front == Front::App && self.offer == Offer::None && matches!(self.face, Face::Open(_)) {
            self.close();
        }
    }

    /// Opens a page. Without one, it is what goes on, or the overview.
    pub fn open(&mut self, tab: Option<Tab>, now: Instant) {
        let first = self.activities(now).first().copied();
        let tab = tab.unwrap_or(first.map_or(Tab::Overview, Activity::tab));
        self.preferred = Activity::ALL
            .into_iter()
            .find(|activity| activity.tab() == tab)
            .or(self.preferred);
        self.turn_to(tab);
    }

    fn turn_to(&mut self, tab: Tab) {
        let is_other = self.face != Face::Open(tab);
        if is_other {
            self.finish();
        }
        if tab == Tab::Notifications {
            self.notice = None;
        }
        self.face = Face::Open(tab);
    }

    /// Brings the shelf out for files that are dragged in any program.
    pub fn offer_shelf(&mut self) {
        if self.offer == Offer::None && self.face != Face::Open(Tab::Shelf) {
            self.turn_to(Tab::Shelf);
            self.offer = Offer::Open;
        }
    }

    /// The files were let go, on the shelf or somewhere else.
    pub fn end_offer(&mut self, is_taken: bool, now: Instant) {
        let end = now + if is_taken { DROPPED } else { LATE };
        self.offer = match self.offer {
            Offer::None => Offer::None,
            Offer::Open => Offer::Until(end),
            Offer::Until(known) => Offer::Until(known.max(end)),
        };
    }

    pub fn search(&mut self) {
        self.finish();
        self.face = Face::Search;
    }

    /// Back to the pill.
    pub fn close(&mut self) {
        self.finish();
        self.face = Face::Pill;
    }

    /// Looking at a finished timer or a reminder is enough to be done with it.
    fn finish(&mut self) {
        self.offer = Offer::None;
        match self.face {
            Face::Open(Tab::Timer) if self.timer.is_done() => {
                self.timer = self.timer.cancel();
                self.end_alert(Activity::Timer);
            }
            Face::Open(Tab::Reminders) => {
                self.reminder = None;
                self.end_alert(Activity::Reminder);
            }
            _ => {}
        }
    }

    fn end_alert(&mut self, activity: Activity) {
        self.alert = self.alert.filter(|(alert, _)| *alert != activity);
    }

    /// A reminder is due.
    pub fn remind(&mut self, text: String, now: Instant) {
        self.show_again(Activity::Reminder);
        self.reminder = Some(text);
        self.alert = Some((Activity::Reminder, now));
    }

    /// Something new arrived in another program.
    pub fn tell(&mut self, text: String, now: Instant) {
        if self.face != Face::Open(Tab::Notifications) {
            self.show_again(Activity::Notice);
            self.notice = Some((text, now));
        }
    }

    /// Takes an activity off the island until it starts again.
    pub fn hide(&mut self, activity: Activity) {
        if !self.hidden.contains(&activity) {
            self.hidden.push(activity);
        }
        self.end_alert(activity);
        match activity {
            Activity::Reminder => self.reminder = None,
            Activity::Notice => self.notice = None,
            Activity::Music | Activity::Timer => {}
        }
        if self.face == Face::Open(activity.tab()) {
            self.close();
        }
    }

    fn show_again(&mut self, activity: Activity) {
        self.hidden.retain(|hidden| *hidden != activity);
    }

    pub fn set_track(&mut self, track: Option<Track>, now: Instant) {
        let was_playing = self.track.as_ref().is_some_and(|track| track.is_playing);
        let is_playing = track.as_ref().is_some_and(|track| track.is_playing);
        self.paused = match (&track, is_playing) {
            (Some(_), false) => self.paused.or(Some(now)),
            _ => None,
        };
        if is_playing && !was_playing {
            self.show_again(Activity::Music);
        }
        self.track = track;
    }

    pub fn set_timer(&mut self, timer: Timer) {
        if timer.is_running() && !self.timer.is_running() {
            self.show_again(Activity::Timer);
        }
        if !timer.is_done() {
            self.end_alert(Activity::Timer);
        }
        self.timer = timer;
    }

    /// Follows the time. Returns whether a timer just ended.
    pub fn advance(&mut self, now: Instant) -> bool {
        let timer = self.timer.advance(now);
        let has_ended = timer.is_done() && !self.timer.is_done();
        self.timer = timer;
        if has_ended {
            self.show_again(Activity::Timer);
            self.alert = Some((Activity::Timer, now));
        }
        let is_over = |since: Instant, time| now.saturating_duration_since(since) >= time;
        if self.alert.is_some_and(|(_, since)| is_over(since, ALERT)) {
            self.alert = None;
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, since)| is_over(*since, NEWS))
        {
            self.notice = None;
        }
        if matches!(self.offer, Offer::Until(end) if end <= now) {
            self.close();
        }
        has_ended
    }

    /// What changes on the island. `has_bars` tells whether the pill shows them.
    pub fn shown(&self, has_bars: bool) -> Shown {
        if !self.is_visible() || self.face == Face::Search {
            return Shown::default();
        }
        let has_music = self.face == Face::Open(Tab::Music);
        Shown {
            clock: true,
            timer: true,
            track: has_music || self.face == Face::Open(Tab::Overview),
            bars: has_music || self.face == Face::Pill && has_bars,
        }
    }

    /// When something changes by itself next. `minute` is when the clock shows a new time.
    pub fn next_change(&self, now: Instant, minute: Instant, shown: Shown) -> Option<Instant> {
        let dropped = match self.offer {
            Offer::Until(end) => Some(end),
            _ => None,
        };
        let mut times = vec![
            self.timer.ends(),
            self.alert.map(|(_, since)| since + ALERT),
            self.notice.as_ref().map(|(_, since)| *since + NEWS),
            dropped,
        ];
        if shown.clock {
            times.push(Some(minute));
            times.push(self.paused.map(|paused| paused + PAUSED));
        }
        if shown.timer {
            times.push(self.timer.ends().map(|ends| second_before(ends, now)));
        }
        if shown.track {
            times.push(self.next_second_of_track(now));
        }
        times.into_iter().flatten().filter(|time| *time > now).min()
    }

    fn next_second_of_track(&self, now: Instant) -> Option<Instant> {
        let track = self.track.as_ref().filter(|track| track.is_playing)?;
        let position = track.position(now);
        let rest = Duration::from_nanos(1_000_000_000 - u64::from(position.subsec_nanos()));
        (position < track.length).then(|| now + rest)
    }
}

/// The next time that is a whole number of seconds before `ends`.
fn second_before(ends: Instant, now: Instant) -> Instant {
    let part = ends.saturating_duration_since(now).subsec_nanos();
    now + Duration::from_nanos(if part == 0 {
        1_000_000_000
    } else {
        part.into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, is_playing: bool, now: Instant) -> Option<Track> {
        Some(Track {
            title: title.to_owned(),
            artist: String::new(),
            album: String::new(),
            app: None,
            is_playing,
            length: Duration::from_secs(200),
            position: Duration::from_millis(1250),
            reported: now,
            cover: None,
        })
    }

    fn with_timer(minutes: u64, now: Instant) -> Island {
        let mut island = Island::default();
        island.set_timer(Timer::default().set_minutes(minutes).toggle(now));
        island
    }

    fn after(now: Instant, seconds: u64) -> Instant {
        now + Duration::from_secs(seconds)
    }

    #[test]
    fn it_leaves_while_a_program_is_in_front() {
        let now = Instant::now();
        let mut island = Island::default();
        assert!(island.is_visible());
        island.open(None, now);
        assert_eq!(island.face(), Face::Open(Tab::Overview));
        island.set_front(Front::App);
        assert_eq!((island.face(), island.is_visible()), (Face::Pill, false));
        island.search();
        assert!(island.is_visible());
        island.close();
        assert!(!island.is_visible());
        island.set_front(Front::Desktop);
        assert!(island.is_visible());
    }

    #[test]
    fn a_finished_timer_shows_above_programs_for_a_moment() {
        let now = Instant::now();
        let mut island = with_timer(5, now);
        island.set_track(track("A", true, now), now);
        island.set_front(Front::App);
        assert!(!island.advance(after(now, 299)));
        assert!(!island.is_visible());
        assert!(island.advance(after(now, 300)));
        assert!(!island.advance(after(now, 301)));
        assert!(island.is_visible());
        let shown = island.activities(after(now, 301));
        assert_eq!(shown, [Activity::Timer, Activity::Music]);
        island.advance(after(now, 312));
        assert!(!island.is_visible());
        assert!(island.timer().is_done());
    }

    #[test]
    fn looking_at_a_finished_timer_ends_it() {
        let now = Instant::now();
        let mut island = with_timer(5, now);
        island.advance(after(now, 300));
        island.open(None, after(now, 301));
        assert_eq!(island.face(), Face::Open(Tab::Timer));
        island.close();
        assert!(!island.timer().is_active());
        assert_eq!(island.activities(after(now, 302)), []);
    }

    #[test]
    fn the_second_activity_can_take_the_first_place() {
        let now = Instant::now();
        let mut island = with_timer(5, now);
        island.set_track(track("A", true, now), now);
        assert_eq!(island.activities(now), [Activity::Music, Activity::Timer]);
        island.open(Some(Tab::Timer), now);
        island.close();
        assert_eq!(island.activities(now), [Activity::Timer, Activity::Music]);
    }

    #[test]
    fn hidden_activities_come_back_when_they_start_again() {
        let now = Instant::now();
        let mut island = with_timer(5, now);
        island.set_track(track("A", true, now), now);
        island.hide(Activity::Music);
        island.set_track(track("B", true, now), now);
        assert_eq!(island.activities(now), [Activity::Timer]);
        island.set_track(track("B", false, now), now);
        island.set_track(track("B", true, now), now);
        assert!(island.activities(now).contains(&Activity::Music));
        island.hide(Activity::Timer);
        island.set_timer(island.timer().toggle(now));
        assert!(!island.activities(now).contains(&Activity::Timer));
        island.set_timer(island.timer().toggle(now));
        assert!(island.activities(now).contains(&Activity::Timer));
    }

    #[test]
    fn paused_and_closed_music_goes_away() {
        let now = Instant::now();
        let mut island = Island::default();
        island.set_track(track("A", false, now), now);
        island.set_track(track("A", false, now), after(now, 100));
        assert_eq!(island.activities(after(now, 119)), [Activity::Music]);
        assert_eq!(island.activities(after(now, 120)), []);
        island.set_track(track("A", true, now), after(now, 121));
        island.open(None, after(now, 122));
        assert_eq!(island.face(), Face::Open(Tab::Music));
        // Some programs report nothing for a moment between two pieces.
        island.set_track(None, after(now, 123));
        assert_eq!(island.face(), Face::Open(Tab::Music));
        assert_eq!(island.activities(after(now, 123)), []);
    }

    #[test]
    fn a_reminder_shows_above_programs_until_someone_looks() {
        let now = Instant::now();
        let mut island = Island::default();
        island.set_track(track("A", true, now), now);
        island.set_front(Front::App);
        island.remind("Call Mum".to_owned(), now);
        assert!(island.is_visible());
        assert_eq!(
            island.activities(now),
            [Activity::Reminder, Activity::Music]
        );
        island.advance(after(now, 12));
        assert!(!island.is_visible());
        island.set_front(Front::Desktop);
        assert_eq!(island.reminder(), Some("Call Mum"));
        island.open(None, after(now, 20));
        island.open(Some(Tab::Reminders), after(now, 20));
        island.open(Some(Tab::Music), after(now, 21));
        assert_eq!(island.reminder(), None);
    }

    #[test]
    fn news_stay_for_a_moment_and_never_cover_programs() {
        let now = Instant::now();
        let mut island = Island::default();
        island.set_track(track("A", true, now), now);
        island.tell("Mail: Your tickets".to_owned(), now);
        assert_eq!(island.activities(now)[0], Activity::Notice);
        assert_eq!(
            island.next_change(now, after(now, 40), island.shown(false)),
            Some(after(now, 6))
        );
        island.advance(after(now, 6));
        assert_eq!(island.activities(after(now, 6)), [Activity::Music]);
        island.set_front(Front::App);
        island.tell("Mail: Another".to_owned(), after(now, 7));
        assert!(!island.is_visible());
        island.set_front(Front::Desktop);
        island.open(Some(Tab::Notifications), after(now, 8));
        assert_eq!(island.notice(), None);
        island.tell("Mail: A third".to_owned(), after(now, 9));
        assert_eq!(island.notice(), None);
    }

    #[test]
    fn the_shelf_comes_out_for_files() {
        let now = Instant::now();
        let mut island = Island::default();
        island.set_front(Front::App);
        island.offer_shelf();
        island.set_front(Front::App);
        assert_eq!(island.face(), Face::Open(Tab::Shelf));
        island.end_offer(false, now);
        island.advance(now + LATE);
        assert!(!island.is_visible());
        // The files arrive before or after the end of the drag.
        for order in [[true, false], [false, true]] {
            island.offer_shelf();
            for is_taken in order {
                island.end_offer(is_taken, now);
            }
            island.advance(now + LATE);
            assert!(island.is_visible());
        }
        let wake = island.next_change(now, after(now, 40), Shown::default());
        assert_eq!(wake, Some(after(now, 3)));
        island.advance(after(now, 3));
        assert!(!island.is_visible());
        // Whoever opened it keeps it open.
        island.set_front(Front::Desktop);
        island.open(Some(Tab::Shelf), now);
        island.offer_shelf();
        island.end_offer(false, now);
        assert_eq!(island.face(), Face::Open(Tab::Shelf));
    }

    #[test]
    fn it_only_wakes_when_something_changes() {
        let now = Instant::now();
        let minute = after(now, 40);
        let next = |island: &Island, now| island.next_change(now, minute, island.shown(false));
        let mut island = Island::default();
        assert_eq!(next(&island, now), Some(minute));
        island.set_front(Front::App);
        assert_eq!(next(&island, now), None);
        island.set_timer(Timer::default().set_minutes(5).toggle(now));
        assert_eq!(next(&island, now), Some(after(now, 300)));
        island.set_front(Front::Desktop);
        assert_eq!(next(&island, now), Some(after(now, 1)));
        let within = now + Duration::from_millis(1400);
        assert_eq!(next(&island, within), Some(after(now, 2)));
        island.set_timer(Timer::default());
        island.set_track(track("A", true, now), now);
        assert_eq!(next(&island, now), Some(minute));
        island.open(None, now);
        let second = now + Duration::from_millis(750);
        assert_eq!(next(&island, now), Some(second));
    }

    #[test]
    fn widgets_wake_it_for_what_they_show() {
        let now = Instant::now();
        let minute = after(now, 40);
        let mut island = with_timer(5, now);
        island.set_track(track("A", true, now), now);
        island.set_front(Front::App);
        let next = |shown| island.next_change(now, minute, shown);
        let nothing = Shown::default();
        assert_eq!(next(nothing), Some(after(now, 300)));
        let clock = Shown {
            clock: true,
            ..nothing
        };
        assert_eq!(next(clock), Some(minute));
        let timer = Shown {
            timer: true,
            ..nothing
        };
        assert_eq!(next(timer.and(clock)), Some(after(now, 1)));
        let track = Shown {
            track: true,
            ..nothing
        };
        let second = now + Duration::from_millis(750);
        assert_eq!(next(track.and(timer)), Some(second));
    }
}
