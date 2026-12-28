//! What a bar in place of Windows' taskbar needs, handled on a thread of its own.

use crate::pinned::{Frame, Room};
use crate::programs::Window;
use crate::window::Handle;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Edge {
    #[default]
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BarEvent {
    /// The bar goes to its edge of this part of the main screen.
    Placed(Room),
    /// The open windows, or the one in front, changed.
    Windows {
        open: Vec<Window>,
        front: Option<Handle>,
    },
    /// Something else has the place of the bar: a program in full screen, or Windows' taskbar.
    Covered(bool),
    /// The number of the menu's item, or none if the menu was closed.
    Chosen(Option<usize>),
    /// Windows' taskbar stays, and this is why.
    Failed(String),
}

/// The strip at an edge of the screen.
#[cfg_attr(not(windows), allow(dead_code))]
fn strip(screen: Frame, edge: Edge, thickness: i32) -> Frame {
    match edge {
        Edge::Bottom => Frame {
            y: screen.bottom() - thickness,
            height: thickness,
            ..screen
        },
        Edge::Left => Frame {
            width: thickness,
            ..screen
        },
        Edge::Right => Frame {
            x: screen.right() - thickness,
            width: thickness,
            ..screen
        },
    }
}

/// Decides when Windows' taskbar goes away again after it was asked for.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Peek {
    quiet_looks: u32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Peek {
    const LOOKS_PER_SECOND: u32 = 2;
    const SECONDS: u32 = 5;

    /// `None` once it is over.
    fn look(self, is_in_use: bool, has_mouse: bool) -> Option<Peek> {
        let quiet_looks = if has_mouse { 0 } else { self.quiet_looks + 1 };
        let is_over = !has_mouse && !is_in_use;
        (!is_over && quiet_looks < Self::LOOKS_PER_SECOND * Self::SECONDS)
            .then_some(Peek { quiet_looks })
    }
}

pub use system::{Bar, put};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{BarEvent, Edge, Peek, strip};
    use crate::com::Com;
    use crate::front::{class_of, is_desktop, is_part_of_shell};
    use crate::hooks::Hooks;
    use crate::menu::{Item, choose};
    use crate::pinned::{Frame, Room, to_frame};
    use crate::programs::{Window, open, root_owner};
    use crate::screen::{is_full, is_mouse_on_shell, is_on, main_screen, whole};
    use crate::taskbar::{
        Guard, hide_windows, is_shutting_down, is_taken_over, is_taskbar, main_taskbar, new_owner,
        restore, take_over,
    };
    use crate::window::{Handle, hwnd, work_area};
    use std::cell::{Cell, OnceCell, RefCell};
    use std::io;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread;
    use std::time::Duration;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
    use windows::Win32::UI::Shell::{
        ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
        ABN_FULLSCREENAPP, ABN_POSCHANGED, APPBARDATA, SHAppBarMessage,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DeregisterShellHookWindow, DestroyWindow,
        DispatchMessageW, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED,
        EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetMessageW, HWND_TOPMOST, KillTimer, MSG,
        OBJID_WINDOW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterShellHookWindow,
        RegisterWindowMessageW, SW_SHOWNA, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, WM_APP,
        WM_DESTROY, WM_DISPLAYCHANGE, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW,
        WS_POPUP,
    };
    use windows::core::{PCWSTR, w};

    const CLASS: PCWSTR = w!("WinFiniteBar");
    const WM_COMMANDS: u32 = WM_APP + 1;
    const WM_BAR: u32 = WM_APP + 2;
    const STOP_TIMEOUT: Duration = Duration::from_secs(8);
    /// Programs open and close several windows at once.
    const LIST: usize = 1;
    const LIST_MS: u32 = 60;
    const PLACE: usize = 2;
    const PLACE_MS: u32 = 300;
    const PEEK: usize = 3;
    const PEEK_MS: u32 = 1000 / Peek::LOOKS_PER_SECOND;
    /// The taskbar stays down if it gets the keyboard while it is still being shown.
    const RISE: usize = 4;
    const RISE_MS: u32 = 300;
    /// A new Explorer can start while the old one still has its taskbar.
    const AGAIN: usize = 5;
    const AGAIN_MS: u32 = 1500;
    /// Explorer may refuse something while it is still starting.
    const MOST_REFUSALS: u32 = 3;

    const WINDOW_CREATED: usize = 1;
    const WINDOW_DESTROYED: usize = 2;
    const WINDOW_ACTIVATED: usize = 4;
    const WINDOW_REPLACED: usize = 13;
    /// Sent since Windows 8, but not documented. Nothing depends on them alone.
    const FULL_SCREEN: [usize; 2] = [53, 54];

    enum Command {
        TakeOver,
        /// Which edge, and how much of the screen is kept free of windows, in logical pixels.
        Reserve(Edge, f32),
        KeepOnTop(Handle),
        Ask(Vec<Item>, Edge, (i32, i32)),
        Peek,
        Stop,
    }

    /// Controls the thread of the bar. Dropping it brings Windows' taskbar back.
    pub struct Bar {
        window: isize,
        commands: Sender<Command>,
        stopped: Receiver<()>,
    }

    impl Bar {
        /// Hides Windows' taskbar as soon as it can be brought back in any case. `folder` keeps
        /// how it was.
        pub fn start(
            folder: PathBuf,
            events: impl Fn(BarEvent) + Send + 'static,
        ) -> io::Result<Bar> {
            let (commands, received) = mpsc::channel();
            let (ready, started) = mpsc::sync_channel(1);
            let (stopping, stopped) = mpsc::channel();
            thread::Builder::new()
                .name("bar".to_owned())
                .spawn(move || {
                    let _stopping = stopping;
                    let Ok(_com) = Com::start() else { return };
                    let created = State::create(folder, Box::new(events), received);
                    let is_running = created.is_ok();
                    let window = created.map(|window| window.0 as isize);
                    if ready.send(window).is_ok() && is_running {
                        run_messages();
                    }
                })?;
            let window = started
                .recv()
                .map_err(|_| io::Error::other("the thread of the bar ended early"))??;
            let bar = Bar {
                window,
                commands,
                stopped,
            };
            bar.send(Command::TakeOver);
            Ok(bar)
        }

        /// Keeps other windows away from an edge. Zero only tells the edge.
        pub fn reserve(&self, edge: Edge, thickness: f32) {
            self.send(Command::Reserve(edge, thickness));
        }

        pub fn keep_on_top(&self, window: Handle) {
            self.send(Command::KeepOnTop(window));
        }

        /// Shows a menu beside this point, on the side that is away from the edge.
        pub fn ask(&self, items: Vec<Item>, edge: Edge, point: (i32, i32)) {
            self.send(Command::Ask(items, edge, point));
        }

        /// Shows Windows' own taskbar for a moment.
        pub fn peek(&self) {
            self.send(Command::Peek);
        }

        fn send(&self, command: Command) {
            if self.commands.send(command).is_ok() {
                let window = HWND(self.window as *mut _);
                // SAFETY: posting to a window that no longer exists only returns an error.
                unsafe { PostMessageW(Some(window), WM_COMMANDS, WPARAM(0), LPARAM(0)) }.ok();
            }
        }
    }

    impl Drop for Bar {
        fn drop(&mut self) {
            self.send(Command::Stop);
            // Nothing is ever sent. If Explorer hangs, the second process does the rest.
            self.stopped.recv_timeout(STOP_TIMEOUT).ok();
        }
    }

    thread_local! {
        static STATE: OnceCell<Rc<State>> = const { OnceCell::new() };
    }

    /// Lives on the thread of the bar. Menus run nested message loops, so nothing here may stay
    /// borrowed while Windows is called.
    struct State {
        window: HWND,
        folder: PathBuf,
        owner: i64,
        events: Box<dyn Fn(BarEvent)>,
        commands: Receiver<Command>,
        taskbar_created: u32,
        shell_hook: u32,
        guard: RefCell<Option<Guard>>,
        hooks: Hooks,
        edge: Cell<Edge>,
        thickness: Cell<f32>,
        /// What Windows keeps free for the bar.
        granted: Cell<Option<Frame>>,
        placed: Cell<Option<Room>>,
        on_top: Cell<Option<Handle>>,
        listed: RefCell<Vec<Window>>,
        front: Cell<Option<Handle>>,
        full_screen: Cell<Option<HWND>>,
        peek: Cell<Option<Peek>>,
        /// The taskbar that was hidden.
        taskbar: Cell<Option<HWND>>,
        refusals: Cell<u32>,
        is_covered: Cell<bool>,
    }

    fn run_messages() {
        let mut message = MSG::default();
        // SAFETY: `message` is writable, and every message is passed on unchanged.
        unsafe {
            while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&raw const message);
            }
        }
    }

    /// The hidden window of the thread, and the numbers of the messages that Explorer sends to it.
    fn make_window() -> io::Result<(HWND, u32, u32)> {
        // SAFETY: the class and its procedure live as long as the program. The window is
        // never shown. It isn't message-only, because those don't receive broadcasts.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&raw const class);
            let instance = Some(class.hInstance);
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                instance,
                None,
            )?;
            let created = RegisterWindowMessageW(w!("TaskbarCreated"));
            Ok((window, created, RegisterWindowMessageW(w!("SHELLHOOK"))))
        }
    }

    impl State {
        fn create(
            folder: PathBuf,
            events: Box<dyn Fn(BarEvent)>,
            commands: Receiver<Command>,
        ) -> io::Result<HWND> {
            let (window, taskbar_created, shell_hook) = make_window()?;
            let state = State {
                window,
                folder,
                owner: new_owner(),
                events,
                commands,
                taskbar_created,
                shell_hook,
                guard: RefCell::default(),
                hooks: Hooks::new(Some(on_window_event)),
                edge: Cell::default(),
                thickness: Cell::default(),
                granted: Cell::default(),
                placed: Cell::default(),
                on_top: Cell::default(),
                listed: RefCell::default(),
                front: Cell::default(),
                full_screen: Cell::default(),
                peek: Cell::default(),
                taskbar: Cell::default(),
                refusals: Cell::default(),
                is_covered: Cell::default(),
            };
            STATE.with(|slot| slot.set(Rc::new(state))).ok();
            Ok(window)
        }

        fn handle(&self, message: u32, wparam: WPARAM) -> bool {
            match message {
                WM_COMMANDS => self.run_commands(),
                WM_BAR => match wparam.0 as u32 {
                    ABN_POSCHANGED => self.place(),
                    ABN_FULLSCREENAPP => self.look_at_front(),
                    _ => {}
                },
                WM_TIMER => self.on_timer(wparam.0),
                // The screens, their size or their free part changed.
                WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                    self.later(PLACE, PLACE_MS);
                    return false;
                }
                WM_DESTROY => {
                    self.leave();
                    // SAFETY: ends the message loop of this thread.
                    unsafe { PostQuitMessage(0) };
                }
                _ if message == self.taskbar_created => {
                    self.take_over();
                    self.later(AGAIN, AGAIN_MS);
                }
                _ if message == self.shell_hook => match wparam.0 {
                    WINDOW_CREATED | WINDOW_DESTROYED | WINDOW_REPLACED => {
                        self.later(LIST, LIST_MS);
                    }
                    code if code & 0x7FFF == WINDOW_ACTIVATED || FULL_SCREEN.contains(&code) => {
                        self.look_at_front();
                    }
                    _ => {}
                },
                _ => return false,
            }
            true
        }

        fn on_timer(&self, timer: usize) {
            // SAFETY: the timer belongs to this window.
            unsafe { KillTimer(Some(self.window), timer) }.ok();
            match timer {
                LIST => self.list(),
                PLACE => self.place(),
                PEEK => self.look_at_peek(),
                RISE => self.raise_taskbar(),
                AGAIN => self.take_over(),
                _ => {}
            }
        }

        fn later(&self, timer: usize, milliseconds: u32) {
            // SAFETY: the window belongs to this thread.
            unsafe { SetTimer(Some(self.window), timer, milliseconds, None) };
        }

        fn run_commands(&self) {
            while let Ok(command) = self.commands.try_recv() {
                match command {
                    Command::TakeOver => self.begin(),
                    Command::Reserve(edge, thickness) => {
                        self.edge.set(edge);
                        self.thickness.set(thickness);
                        self.placed.set(None);
                        self.place();
                    }
                    Command::KeepOnTop(window) => {
                        self.on_top.set(Some(window));
                        self.raise();
                    }
                    Command::Ask(items, edge, point) => {
                        let chosen = choose(self.window, &items, edge, point);
                        (self.events)(BarEvent::Chosen(chosen));
                    }
                    Command::Peek => self.start_peek(),
                    Command::Stop => {
                        // SAFETY: the window belongs to this thread and is destroyed once.
                        unsafe { DestroyWindow(self.window) }.ok();
                    }
                }
            }
        }

        /// Without the second process nothing would bring the taskbar back after a crash.
        fn begin(&self) {
            match Guard::start(self.owner) {
                Ok(guard) => {
                    self.guard.replace(Some(guard));
                    // SAFETY: the window belongs to this thread.
                    unsafe { RegisterShellHookWindow(self.window) }.ok().ok();
                    self.take_over();
                }
                Err(e) => (self.events)(BarEvent::Failed(e.to_string())),
            }
        }

        fn hide_taskbar(&self) {
            match take_over(&self.folder, self.window.0 as isize, self.owner) {
                Ok(()) => self.refusals.set(0),
                // Explorer tells everyone as soon as it has a taskbar.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) if self.refusals.get() < MOST_REFUSALS => {
                    self.refusals.set(self.refusals.get() + 1);
                    self.later(AGAIN, AGAIN_MS);
                }
                Err(e) => (self.events)(BarEvent::Failed(e.to_string())),
            }
        }

        /// Explorer showed it again.
        fn hide_again(&self) {
            // Without the file nobody would know that it has to come back.
            if is_taken_over(&self.folder) {
                hide_windows();
            } else {
                self.hide_taskbar();
            }
        }

        /// Can be repeated. Everything that an earlier Explorer knew is told again.
        fn take_over(&self) {
            self.hooks.clear();
            self.granted.set(None);
            self.taskbar.set(main_taskbar());
            self.hide_taskbar();
            for event in [
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_CLOAKED,
                EVENT_OBJECT_UNCLOAKED,
                EVENT_SYSTEM_FOREGROUND,
            ] {
                self.hooks.set(event, true);
            }
            self.place();
            self.list();
            self.look_at_front();
        }

        fn leave(&self) {
            self.hooks.clear();
            self.free();
            // SAFETY: the window belongs to this thread.
            unsafe { DeregisterShellHookWindow(self.window) }.ok().ok();
            // The taskbar would show for a moment at the next start otherwise.
            if !is_shutting_down() {
                // If this fails, the second process tries it for longer.
                restore(&self.folder).ok();
            }
            self.guard.take();
        }

        /// Asks for a part of the screen, and tells where the bar goes.
        fn place(&self) {
            let screen = main_screen();
            let (Some((work, scale)), Some(whole)) = (work_area(screen), whole(screen)) else {
                return;
            };
            let thickness = (self.thickness.get() * scale).round() as i32;
            let frame = if thickness > 0 {
                self.ask_for(strip(whole, self.edge.get(), thickness))
            } else {
                self.free();
                to_frame(work)
            };
            let room = Room { frame, scale };
            if self.placed.replace(Some(room)) != Some(room) {
                (self.events)(BarEvent::Placed(room));
            }
        }

        fn ask_for(&self, wanted: Frame) -> Frame {
            let mut data = self.bar_data();
            if self.granted.get().is_none() {
                data.uCallbackMessage = WM_BAR;
                tell(ABM_NEW, &mut data);
            }
            let (edge, thickness) = match self.edge.get() {
                Edge::Bottom => (ABE_BOTTOM, wanted.height),
                Edge::Left => (ABE_LEFT, wanted.width),
                Edge::Right => (ABE_RIGHT, wanted.width),
            };
            data.uEdge = edge;
            data.rc = RECT {
                left: wanted.x,
                top: wanted.y,
                right: wanted.right(),
                bottom: wanted.bottom(),
            };
            // Other bars at the same edge move this one away from it.
            tell(ABM_QUERYPOS, &mut data);
            let mut granted = strip(to_frame(data.rc), self.edge.get(), thickness);
            if self.granted.get() != Some(granted) {
                data.rc = RECT {
                    left: granted.x,
                    top: granted.y,
                    right: granted.right(),
                    bottom: granted.bottom(),
                };
                tell(ABM_SETPOS, &mut data);
                granted = to_frame(data.rc);
                self.granted.set(Some(granted));
            }
            granted
        }

        fn free(&self) {
            if self.granted.take().is_some() {
                tell(ABM_REMOVE, &mut self.bar_data());
            }
        }

        fn bar_data(&self) -> APPBARDATA {
            APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: self.window,
                ..Default::default()
            }
        }

        /// Lists the open windows again. Known ones keep their order, and new ones go last.
        fn list(&self) {
            let mut open = open();
            {
                let listed = self.listed.borrow();
                let known = |window: &Window| {
                    listed
                        .iter()
                        .position(|known| known.handle == window.handle)
                        .unwrap_or(usize::MAX)
                };
                open.sort_by_key(known);
                if *listed == open {
                    return;
                }
            }
            self.listed.replace(open);
            self.report_windows();
            self.look_at_front();
        }

        fn report_windows(&self) {
            (self.events)(BarEvent::Windows {
                open: self.listed.borrow().clone(),
                front: self.front.get(),
            });
        }

        fn look_at_front(&self) {
            let taskbar = main_taskbar();
            if taskbar.is_some() && taskbar != self.taskbar.get() {
                self.later(AGAIN, AGAIN_MS);
            }
            // SAFETY: takes no arguments.
            let window = unsafe { GetForegroundWindow() };
            let is_known = window != self.window && !is_part_of_shell(window);
            if is_known {
                let owner = Handle(root_owner(window).0 as isize);
                if self.front.replace(Some(owner)) != Some(owner) {
                    self.report_windows();
                    // Some windows only get their button after they were shown.
                    self.later(LIST, LIST_MS);
                }
            }
            let is_here = is_known && is_on(window, main_screen());
            if is_here || is_desktop(&class_of(window)) {
                self.full_screen.set(Some(window));
            }
            if !self.full_screen.get().is_some_and(is_full) {
                self.full_screen.set(None);
            }
            self.report_cover();
            self.raise();
        }

        fn report_cover(&self) {
            let is_covered = self.full_screen.get().is_some() || self.peek.get().is_some();
            if self.is_covered.replace(is_covered) != is_covered {
                (self.events)(BarEvent::Covered(is_covered));
            }
        }

        /// Other windows that stay on top may have come later.
        fn raise(&self) {
            let Some(window) = self.on_top.get().filter(|_| !self.is_covered.get()) else {
                return;
            };
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
            // SAFETY: the window handle came from the UI toolkit.
            unsafe { SetWindowPos(hwnd(window), Some(HWND_TOPMOST), 0, 0, 0, 0, flags) }.ok();
        }

        fn start_peek(&self) {
            let Some(taskbar) = main_taskbar() else {
                return;
            };
            self.peek.set(Some(Peek::default()));
            self.report_cover();
            // SAFETY: only asks Explorer's window.
            unsafe { ShowWindow(taskbar, SW_SHOWNA) }.ok().ok();
            self.later(RISE, RISE_MS);
        }

        /// A taskbar that hides itself comes up when it gets the keyboard.
        fn raise_taskbar(&self) {
            if let Some(taskbar) = main_taskbar() {
                // SAFETY: only asks Windows, which may refuse it.
                unsafe { SetForegroundWindow(taskbar) }.ok().ok();
            }
            self.later(PEEK, PEEK_MS);
        }

        fn look_at_peek(&self) {
            let Some(peek) = self.peek.get() else {
                return;
            };
            // SAFETY: takes no arguments.
            let is_in_use = is_part_of_shell(unsafe { GetForegroundWindow() });
            self.peek.set(peek.look(is_in_use, is_mouse_on_shell()));
            if self.peek.get().is_some() {
                self.later(PEEK, PEEK_MS);
            } else {
                self.hide_again();
                self.report_cover();
                self.raise();
            }
        }
    }

    fn tell(message: u32, data: &mut APPBARDATA) {
        // SAFETY: `data` is initialized and writable.
        unsafe { SHAppBarMessage(message, data) };
    }

    extern "system" fn on_message(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let state = STATE.with(|slot| slot.get().cloned());
        if state.is_some_and(|state| state.handle(message, wparam)) {
            return LRESULT(0);
        }
        // SAFETY: passes on exactly what Windows sent.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    extern "system" fn on_window_event(
        _: HWINEVENTHOOK,
        event: u32,
        window: HWND,
        object: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        let Some(state) = STATE.with(|slot| slot.get().cloned()) else {
            return;
        };
        if object != OBJID_WINDOW.0 {
            return;
        }
        match event {
            EVENT_OBJECT_SHOW => {
                if state.peek.get().is_none() && is_taskbar(window) {
                    state.hide_again();
                }
            }
            EVENT_SYSTEM_FOREGROUND => state.look_at_front(),
            _ => state.later(LIST, LIST_MS),
        }
    }

    /// Moves the window of the bar and gives it this size.
    pub fn put(window: Handle, frame: Frame) {
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        let (width, height) = (frame.width.max(1), frame.height.max(1));
        // SAFETY: the window handle came from the UI toolkit. If the window can't be moved, it
        // stays where it is.
        unsafe { SetWindowPos(hwnd(window), None, frame.x, frame.y, width, height, flags) }.ok();
    }
}

#[cfg(not(windows))]
mod system {
    use super::{BarEvent, Edge, Frame};
    use crate::menu::Item;
    use crate::window::Handle;
    use std::io;
    use std::path::PathBuf;

    /// Does nothing outside Windows.
    pub struct Bar;

    impl Bar {
        pub fn start(_: PathBuf, _: impl Fn(BarEvent) + Send + 'static) -> io::Result<Bar> {
            Ok(Bar)
        }

        pub fn reserve(&self, _: Edge, _: f32) {}

        pub fn keep_on_top(&self, _: Handle) {}

        pub fn ask(&self, _: Vec<Item>, _: Edge, _: (i32, i32)) {}

        pub fn peek(&self) {}
    }

    pub fn put(_: Handle, _: Frame) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Frame = Frame {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    #[test]
    fn strips_lie_at_their_edge() {
        let cases = [
            (Edge::Bottom, (0, 1000, 1920, 80)),
            (Edge::Left, (0, 0, 80, 1080)),
            (Edge::Right, (1840, 0, 80, 1080)),
        ];
        for (edge, (x, y, width, height)) in cases {
            let expected = Frame {
                x,
                y,
                width,
                height,
            };
            assert_eq!(strip(SCREEN, edge, 80), expected, "{edge:?}");
        }
    }

    #[test]
    fn the_taskbar_goes_when_it_is_left_alone() {
        let start = Peek::default();
        assert_eq!(start.look(false, false), None);
        assert_eq!(start.look(false, true), Some(start));
        let mut peek = Some(start);
        let looks = std::iter::from_fn(|| {
            peek = peek?.look(true, false);
            peek
        });
        assert_eq!(looks.count(), 9);
        let used = Peek { quiet_looks: 9 }.look(true, true);
        assert_eq!(used, Some(start));
    }
}
