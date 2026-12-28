//! What happens on the island's pages.

use super::board::News;
use super::{App, ICON_SCALE, Message, unix_now};
use crate::island::Tab;
use crate::island::hover::Wish;
use crate::item::Command;
use crate::reminders::calendar::Calendar;
use crate::view::pages::{Event, NoticeEvent, OverviewEvent, ReminderEvent};
use crate::view::panels;
use iced::Task;
use jiff::Zoned;
use jiff::civil::Weekday;
use std::thread;
use std::time::Instant;
use winfinite_platform::preferences::Preferences;
use winfinite_platform::shell::{self, Action};

pub(super) fn week_start(preferences: &Preferences) -> Weekday {
    Weekday::from_monday_zero_offset(preferences.week_start).unwrap_or(Weekday::Monday)
}

impl App {
    /// What went wrong on the pages since the last call.
    pub(super) fn take_problems(&mut self) -> Vec<String> {
        let island = self.island.as_mut();
        island.map_or(Vec::new(), |island| {
            std::mem::take(&mut island.board.problems)
        })
    }

    pub(super) fn on_news(&mut self, news: News) -> Task<Message> {
        if let Some((island, live)) = self.island.as_mut().zip(self.live.as_mut()) {
            island.board.on_news(news, live);
        }
        self.settle()
    }

    /// Opens the page that someone chose, or the one that fits best now.
    pub(super) fn open_page(&mut self, tab: Option<Tab>) -> Task<Message> {
        let now = Instant::now();
        self.change_rules(|rules| rules.open(tab, now));
        if let Some(island) = &mut self.island {
            let pages = &mut island.board.pages;
            pages.is_arranging = false;
            pages.calendar = Calendar::new(Zoned::now().date());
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
        match event {
            Event::Open(tab) => return self.open_page(Some(tab)),
            Event::Panel(event) => self.on_panel(event),
            Event::Overview(event) => return self.on_overview(event),
            Event::Reminders(event) => self.on_reminders(event),
            Event::Notices(event) => return self.on_notices(event),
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
        let Some(board) = self.island.as_ref().map(|island| &island.board) else {
            return Task::none();
        };
        let Some(notifications) = board.notifications() else {
            return Task::none();
        };
        match event {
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
