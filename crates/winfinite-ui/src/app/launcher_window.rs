//! Showing, hiding and sizing the launcher.

use super::windows::with_handle;
use super::{App, Message};
use crate::look::Look;
use crate::view::launcher as launcher_view;
use iced::animation::{Animation, Easing};
use iced::widget::operation;
use iced::{Task, window};
use std::time::{Duration, Instant};
use winfinite_platform::window::{activate, apply_surface, place_under_cursor};

impl App {
    pub(super) fn follow_selection(&self) -> Task<Message> {
        let row = self.look.resolved.theme.layout.row_height;
        let offset = iced::widget::scrollable::AbsoluteOffset {
            x: 0.0,
            y: self.launcher.first() as f32 * row,
        };
        operation::scroll_to(launcher_view::RESULTS, offset)
    }

    /// Makes the window as tall as its content.
    pub(super) fn fit(&mut self) -> Task<Message> {
        if self.island.is_some() {
            return self.settle();
        }
        let size = launcher_view::size(&self.launcher, &self.look);
        if size == self.window_size {
            return Task::none();
        }
        self.window_size = size;
        window::resize(self.window, size)
    }

    pub(super) fn show(&mut self) -> Task<Message> {
        self.is_visible = true;
        self.searcher.wake();
        self.launcher.reset();
        self.list_apps();
        self.watch.watch(Some(self.theme_file()));
        if self.island.is_some() {
            let opened = self.open_search();
            return Task::batch([self.search(String::new()), opened]);
        }
        self.had_focus = false;
        self.start_fade();
        let search = self.search(String::new());
        let tallest = launcher_view::tallest(&self.look);
        let window = self.window;
        let place = with_handle(window, move |handle| {
            place_under_cursor(handle, tallest.width, tallest.height);
        });
        let activate = with_handle(window, |handle| {
            activate(handle);
        });
        Task::batch([
            search,
            self.dress()
                .chain(place)
                .chain(window::set_mode(window, window::Mode::Windowed))
                .chain(activate)
                .chain(operation::focus(launcher_view::INPUT)),
        ])
    }

    fn start_fade(&mut self) {
        let duration = u64::from(self.look.resolved.theme.motion.milliseconds);
        self.faded = (duration > 0).then(|| Look {
            strength: 0.0,
            ..self.look.clone()
        });
        self.fade = Animation::new(false)
            .easing(Easing::EaseOut)
            .duration(Duration::from_millis(duration))
            .go(true, Instant::now());
    }

    pub(super) fn hide(&mut self) -> Task<Message> {
        self.is_visible = false;
        self.faded = None;
        self.searcher.rest();
        if self.settings_window.is_none() {
            self.watch.watch(None);
        }
        if self.island.is_some() {
            return self.close_island();
        }
        self.launcher.reset();
        let hide = window::set_mode(self.window, window::Mode::Hidden);
        hide.chain(self.fit())
    }

    /// Applies the theme's window material.
    pub(super) fn dress(&mut self) -> Task<Message> {
        if self.island.is_some() {
            return Task::none();
        }
        let surface = self.look.resolved.theme.surface;
        let radius = self.look.resolved.theme.shape.radius;
        let is_dark = self.look.palette().is_dark;
        with_handle(self.window, move |handle| {
            apply_surface(handle, surface, is_dark, radius);
        })
    }
}
