//! What happens on the island's pages.

use super::board::News;
use super::windows::with_handle;
use super::{App, ICON_SCALE, Mailbox, Message, unix_now};
use crate::island::hover::Wish;
use crate::island::{Face, Island, Tab};
use crate::item::Command;
use crate::reminders::calendar::Calendar;
use crate::view::pages::{
    CLIPBOARD_CARDS, ClipboardEvent, Event, NoticeEvent, OverviewEvent, ReminderEvent, ShelfEvent,
};
use crate::view::panels;
use iced::mouse::ScrollDelta;
use iced::widget::operation::{self, AbsoluteOffset};
use iced::{Task, window};
use jiff::Zoned;
use jiff::civil::Weekday;
use std::path::PathBuf;
use std::thread;
use std::time::Instant;
use winfinite_platform::drag::{Effect, drag_files};
use winfinite_platform::preferences::Preferences;
use winfinite_platform::shell::{self, Action};

/// How far one step of the wheel goes.
const WHEEL: f32 = 60.0;

pub(super) fn week_start(preferences: &Preferences) -> Weekday {
    Weekday::from_monday_zero_offset(preferences.week_start).unwrap_or(Weekday::Monday)
}

/// Explorer only answers once it is done with the files, so this waits on a thread of its own.
fn drag(id: window::Id, files: Vec<PathBuf>, effect: Effect, mailbox: Mailbox) -> Task<Message> {
    if files.is_empty() {
        return Task::none();
    }
    with_handle(id, move |handle| {
        thread::spawn(move || {
            // If it fails, the files are where they were.
            let done = drag_files(handle, &files, effect).ok().flatten();
            mailbox.send(Message::News(News::Dragged(files, done)));
        });
    })
}

impl App {
    /// What went wrong on the pages since the last call.
    pub(super) fn take_problems(&mut self) -> Vec<String> {
        let island = self.island.as_mut();
        island.map_or(Vec::new(), |island| {
            std::mem::take(&mut island.board.problems)
        })
    }

    /// The settings are the place for them. The pill says so while they are closed.
    pub(super) fn show_problems(&mut self) {
        if self.settings_window.is_some() {
            let problems = self.take_problems();
            if !problems.is_empty() {
                self.page.complain(problems.join("\n"));
            }
        } else if let Some((island, live)) = self.island.as_mut().zip(self.live.as_mut()) {
            let has_any = !island.board.problems.is_empty();
            if has_any && !island.board.has_complained {
                let text = "Something can't be saved. Open the settings";
                live.rules.tell(text.to_owned(), Instant::now());
            }
            island.board.has_complained = has_any;
        }
    }

    pub(super) fn on_news(&mut self, news: News) -> Task<Message> {
        if let Some((island, live)) = self.island.as_mut().zip(self.live.as_mut()) {
            let is_about_notices = matches!(news, News::Notices(..));
            island.board.on_news(news, live);
            if is_about_notices {
                self.count_notices();
            }
        }
        self.settle()
    }

    pub(super) fn count_notices(&mut self) {
        let island = self.island.as_ref();
        self.set_badges(
            island
                .map(|island| island.board.counts())
                .unwrap_or_default(),
        );
    }

    /// Opens the page that someone chose, or the one that fits best now.
    pub(super) fn open_page(&mut self, tab: Option<Tab>) -> Task<Message> {
        let now = Instant::now();
        let shown = self.settings.pages.shown();
        self.change_rules(|rules| {
            rules.open(tab, now);
            // What goes on may belong to a page that isn't wanted.
            let is_shown = |tab: &Tab| rules.face() == Face::Open(*tab);
            if !shown.iter().any(is_shown)
                && let Some(first) = shown.first()
            {
                rules.open(Some(*first), now);
            }
        });
        let has_reminders = self.live.as_ref().is_some_and(|live| {
            live.rules.face() == Face::Open(Tab::Reminders) && live.rules.reminder().is_some()
        });
        if let Some(island) = &mut self.island {
            let today = Calendar::new(Zoned::now().date());
            let missed = island.board.missed.filter(|_| has_reminders);
            if has_reminders {
                island.board.missed = None;
            }
            let pages = &mut island.board.pages;
            pages.is_arranging = false;
            pages.calendar = missed.map_or(today, |day| today.choose(day));
            pages.clips.choose(None);
            pages.clips.look_for(String::new());
            island.board.look_at_shelf();
            let pages = &mut island.board.pages;
            if let Some(tab) = tab {
                pages.overview.count(tab);
                island.board.save_overview();
            }
        }
        self.request_page_icons();
        self.settle()
    }

    /// The mouse came to the island or left it.
    pub(super) fn on_hover(&mut self, is_inside: bool) -> Task<Message> {
        let now = Instant::now();
        let is_wanted = self.settings.pages.opens_on_hover;
        if let Some(island) = self.island.as_mut().filter(|_| is_wanted) {
            if is_inside {
                island.hover.enter(now);
            } else {
                island.hover.leave(now);
            }
        }
        self.settle()
    }

    /// What the mouse wants by resting on the island or by staying away.
    pub(super) fn follow_hover(&mut self) -> Option<Task<Message>> {
        let (island, live) = self.island.as_mut().zip(self.live.as_ref())?;
        let is_kept = self.had_focus || live.seek.is_some();
        let wish = island
            .hover
            .wish(Instant::now(), live.rules.face(), is_kept);
        wish.map(|wish| match wish {
            Wish::Open => self.open_page(None),
            Wish::Close => self.close_island(),
        })
    }

    pub(super) fn list_favourites(&mut self) {
        if let Some(island) = &mut self.island {
            island.board.set_apps(&self.apps, &self.usage, unix_now());
            self.request_page_icons();
        }
    }

    pub(super) fn request_page_icons(&mut self) {
        let size = (self.look.resolved.theme.layout.icon * ICON_SCALE).ceil() as u32;
        if let Some(island) = self.island.as_ref().filter(|_| size > 0) {
            self.icons.request(island.board.with_icons(), size);
        }
    }

    pub(super) fn on_page_of_island(&mut self, event: Event) -> Task<Message> {
        self.change_rules(Island::keep);
        match event {
            Event::Open(tab) => return self.open_page(Some(tab)),
            Event::Panel(event) => self.on_panel(event),
            Event::Overview(event) => return self.on_overview(event),
            Event::Reminders(event) => self.on_reminders(event),
            Event::Notices(event) => return self.on_notices(event),
            Event::Clipboard(event) => return self.on_clipboard(event),
            Event::Shelf(event) => return self.on_shelf(event),
        }
        self.settle()
    }

    fn on_clipboard(&mut self, event: ClipboardEvent) -> Task<Message> {
        let Some(board) = self.island.as_mut().map(|island| &mut island.board) else {
            return Task::none();
        };
        let clips = &mut board.pages.clips;
        match event {
            ClipboardEvent::Remember => {
                self.settings.pages.keeps_clipboard = true;
                board.follow(&self.settings);
                self.save_settings();
            }
            ClipboardEvent::Pause => clips.is_paused = !clips.is_paused,
            ClipboardEvent::Choose(kind) => clips.choose(kind),
            ClipboardEvent::Typed(search) => clips.look_for(search),
            ClipboardEvent::Use(id) => {
                board.use_clip(id);
                // Whoever wants to paste it needs the keyboard where it was.
                return self.leave();
            }
            ClipboardEvent::Pin(id) => {
                if clips.toggle_pin(id) {
                    board.save_pins();
                }
            }
            ClipboardEvent::Remove(id) => {
                if clips.remove(id) {
                    board.save_pins();
                }
            }
            ClipboardEvent::Clear => clips.clear(),
            ClipboardEvent::Turned(delta) => {
                let x = match delta {
                    ScrollDelta::Lines { x, y } => (x + y) * WHEEL,
                    ScrollDelta::Pixels { x, y } => x + y,
                };
                let offset = AbsoluteOffset { x: -x, y: 0.0 };
                return operation::scroll_by(CLIPBOARD_CARDS, offset);
            }
        }
        self.settle()
    }

    fn on_shelf(&mut self, event: ShelfEvent) -> Task<Message> {
        let Some(board) = self.island.as_mut().map(|island| &mut island.board) else {
            return Task::none();
        };
        let tray = &mut board.pages.tray;
        match event {
            ShelfEvent::Choose(effect) => tray.effect = effect,
            ShelfEvent::Remove(path) => {
                tray.shelf.remove(&path);
                board.shelf_changed();
            }
            ShelfEvent::Clear => {
                tray.shelf.clear();
                board.shelf_changed();
            }
            ShelfEvent::Drag(one) => {
                let items = tray.shelf.items().iter();
                let items = items.filter(|item| {
                    !item.is_missing && one.as_ref().is_none_or(|one| *one == item.path)
                });
                let files: Vec<PathBuf> = items.map(|item| item.path.clone()).collect();
                let effect = tray.effect;
                return drag(self.window, files, effect, self.mailbox.clone());
            }
        }
        self.settle()
    }

    /// Files are held over the island, were let go there, or left again.
    pub(super) fn on_files(&mut self, event: &window::Event) -> Task<Message> {
        let now = Instant::now();
        if !self.settings.pages.shown().contains(&Tab::Shelf) {
            return Task::none();
        }
        match event {
            window::Event::FileHovered(_) => self.change_rules(|rules| rules.hold(true, now)),
            window::Event::FilesHoveredLeft => self.change_rules(|rules| rules.hold(false, now)),
            window::Event::FileDropped(path) => {
                if let Some(island) = &mut self.island
                    && island.board.pages.tray.shelf.add([path.clone()])
                {
                    island.board.shelf_changed();
                }
                self.change_rules(|rules| rules.take(now));
            }
            _ => {}
        }
        self.settle()
    }

    fn on_panel(&mut self, event: panels::Event) {
        let Some((island, live)) = self.island.as_mut().zip(self.live.as_mut()) else {
            return;
        };
        match event {
            panels::Event::Volume(share) => island.board.set_volume(share),
            panels::Event::Mute => island.board.toggle_mute(),
            event => live.on_panel(event),
        }
    }

    fn on_overview(&mut self, event: OverviewEvent) -> Task<Message> {
        let Some(island) = &mut self.island else {
            return Task::none();
        };
        let pages = &mut island.board.pages;
        match event {
            OverviewEvent::Arrange => pages.is_arranging = !pages.is_arranging,
            OverviewEvent::Toggle(tile) => pages.overview.toggle(tile),
            OverviewEvent::MostUsed(is_most_used) => pages.overview.is_most_used = is_most_used,
            OverviewEvent::Launch(index) => {
                let Some(app) = pages.apps.get(index).cloned() else {
                    return Task::none();
                };
                if let Some(action) = app.action(Command::Open) {
                    self.perform(app, action);
                }
                return self.close_island();
            }
        }
        island.board.save_overview();
        self.settle()
    }

    fn on_reminders(&mut self, event: ReminderEvent) {
        let Some((island, live)) = self.island.as_mut().zip(self.live.as_ref()) else {
            return;
        };
        let pages = &mut island.board.pages;
        match event {
            ReminderEvent::Typed(text) => pages.draft = text,
            ReminderEvent::Add => {
                let Some(Ok(draft)) = pages.understood(live.time.datetime()) else {
                    return;
                };
                let day = draft.at.date();
                if pages.reminders.add(draft) {
                    pages.draft.clear();
                    pages.calendar = pages.calendar.choose(day);
                    island.board.save_reminders();
                }
            }
            ReminderEvent::Remove(reminder) => {
                pages.reminders.remove(&reminder);
                island.board.save_reminders();
            }
            ReminderEvent::Choose(day) => pages.calendar = pages.calendar.choose(day),
            ReminderEvent::Turn { is_forward } => pages.calendar = pages.calendar.turn(is_forward),
            ReminderEvent::ZoomOut => pages.calendar = pages.calendar.zoom_out(),
            ReminderEvent::OpenMonth(month) => pages.calendar = pages.calendar.open_month(month),
            ReminderEvent::OpenYear(year) => pages.calendar = pages.calendar.open_year(year),
        }
    }

    fn on_notices(&mut self, event: NoticeEvent) -> Task<Message> {
        if event == NoticeEvent::SwitchOn {
            self.settings.pages.shows_notifications = true;
            if let Some(island) = &mut self.island {
                island.board.follow(&self.settings);
            }
            self.save_settings();
            return self.settle();
        }
        let Some(board) = self.island.as_ref().map(|island| &island.board) else {
            return Task::none();
        };
        let Some(notifications) = board.notifications() else {
            return Task::none();
        };
        match event {
            NoticeEvent::SwitchOn => {}
            NoticeEvent::Ask => notifications.ask(),
            NoticeEvent::Remove(id) => notifications.remove(id),
            NoticeEvent::Clear => notifications.clear(),
            NoticeEvent::Open(id) => {
                let notice = board.pages.notices.iter().find(|notice| notice.id == id);
                let app = notice.map(|notice| notice.app_id.clone());
                if let Some(app) = app.filter(|app| !app.is_empty()) {
                    notifications.remove(id);
                    // A program that is gone by now has nothing more to say.
                    thread::spawn(move || shell::perform(&Action::LaunchApp(app)).ok());
                    return self.close_island();
                }
            }
        }
        Task::none()
    }
}
