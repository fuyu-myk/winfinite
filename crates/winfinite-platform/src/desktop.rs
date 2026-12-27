//! The hotkey, the tray icon and changes to system settings, handled on a thread of their own.

use crate::hotkey::HotkeyError;
use crate::window::Handle;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopEvent {
    /// The hotkey was pressed, the tray icon clicked or the program started again.
    Show,
    OpenSettings,
    Quit,
    /// The hotkey was free before but isn't any more.
    HotkeyLost(HotkeyError),
    /// Colours, contrast, animation, text size or the screens changed.
    PreferencesChanged,
    WallpaperChanged,
    PowerChanged,
    /// The clock was set, or the computer woke up.
    TimeChanged,
    /// A program came to the front, or the desktop did. Only sent when asked for.
    FrontChanged {
        window: Handle,
        is_app: bool,
    },
    /// Chosen from the menu of an activity.
    HideActivity,
    /// Chosen from the menu of a widget.
    RemoveWidget,
    /// A menu left the keyboard to nobody.
    MenuClosed,
}

/// What a menu is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Activity,
    Widget,
}

/// Whether the hotkey should stay away while this program is in front.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_paused_in(program: &str, paused_apps: &[String]) -> bool {
    let plain = |name: &str| {
        let name = name.rsplit(['\\', '/']).next().unwrap_or(name).trim();
        let name = name.to_lowercase();
        name.strip_suffix(".exe")
            .map_or(name.clone(), str::to_owned)
    };
    let program = plain(program);
    !program.is_empty() && paused_apps.iter().any(|app| plain(app) == program)
}

#[cfg(windows)]
pub(crate) use system::app_icon;
pub use system::{Desktop, is_only_instance, quit_running_copy};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{DesktopEvent, Subject, is_paused_in};
    use crate::front::{front, program_of};
    use crate::hotkey::{Hotkey, HotkeyError, Key};
    use crate::window::Handle;
    use std::cell::{Cell, OnceCell, RefCell};
    use std::ffi::c_void;
    use std::io;
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
    use std::thread::{self, JoinHandle};
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, ERROR_HOTKEY_ALREADY_REGISTERED, GetLastError,
        HINSTANCE, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WIN32_ERROR, WPARAM,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{
        CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
        UnregisterHotKey, VK_F1, VK_OEM_3, VK_RETURN, VK_SPACE,
    };
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyMenu, DestroyWindow, DispatchMessageW, EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_MINIMIZESTART, FindWindowW, GetCursorPos, GetForegroundWindow, GetMessageW,
        GetSystemMetrics, GetWindowThreadProcessId, HICON, IDI_APPLICATION, IMAGE_ICON, KillTimer,
        LR_SHARED, LoadIconW, LoadImageW, MF_SEPARATOR, MF_STRING, MSG, PBT_APMPOWERSTATUSCHANGE,
        PBT_APMRESUMEAUTOMATIC, PostMessageW, PostQuitMessage, RegisterClassW,
        RegisterWindowMessageW, SM_CXSMICON, SPI_SETDESKWALLPAPER, SetForegroundWindow, SetTimer,
        TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WINEVENT_OUTOFCONTEXT,
        WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE,
        WM_DWMCOLORIZATIONCOLORCHANGED, WM_HOTKEY, WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP,
        WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_TIMECHANGE, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW,
        WS_POPUP,
    };
    use windows::core::{PCWSTR, w};
    use winfinite_core::DISPLAY_NAME;

    const CLASS: PCWSTR = w!("WinFiniteDesktop");
    const MUTEX: PCWSTR = w!(r"Local\WinFinite");
    const WM_COMMANDS: u32 = WM_APP + 1;
    const WM_TRAY: u32 = WM_APP + 2;
    const WM_SHOW: u32 = WM_APP + 3;
    const WM_LEAVE: u32 = WM_APP + 4;
    const QUIT_TIMEOUT_MS: u32 = 10_000;
    const HOTKEY_ID: i32 = 1;
    const TRAY_ID: u32 = 1;
    const APP_ICON: u16 = 1;
    const LOOK_AGAIN: usize = 1;
    /// How long minimising takes at most.
    const LOOK_AGAIN_MS: u32 = 400;

    const MENU_OPEN: usize = 1;
    const MENU_SETTINGS: usize = 2;
    const MENU_QUIT: usize = 3;
    const MENU_HIDE: usize = 4;
    const MENU_REMOVE: usize = 5;

    /// Tells a copy that is already running to show itself. Returns whether this is the first one.
    pub fn is_only_instance() -> bool {
        // SAFETY: the name is a constant. The handle stays open until the process ends, which is
        // what marks this instance as running.
        unsafe {
            if CreateMutexW(None, false, MUTEX).is_ok() && GetLastError() != ERROR_ALREADY_EXISTS {
                return true;
            }
            if let Ok(window) = FindWindowW(CLASS, None) {
                let mut process = 0;
                GetWindowThreadProcessId(window, Some(&raw mut process));
                // Without this the other copy may only flash in the taskbar.
                AllowSetForegroundWindow(process).ok();
                PostMessageW(Some(window), WM_SHOW, WPARAM(0), LPARAM(0)).ok();
            }
        }
        false
    }

    /// Asks a running copy to quit and waits until its files are free.
    pub fn quit_running_copy() -> io::Result<()> {
        // SAFETY: the class name is a constant, and the handle is closed once after its last use.
        unsafe {
            let Ok(window) = FindWindowW(CLASS, None) else {
                return Ok(());
            };
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&raw mut process));
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, false, process)?;
            let result = PostMessageW(Some(window), WM_LEAVE, WPARAM(0), LPARAM(0))
                .map(|()| WaitForSingleObject(handle, QUIT_TIMEOUT_MS));
            CloseHandle(handle)?;
            match result? {
                WAIT_OBJECT_0 => Ok(()),
                _ => Err(io::ErrorKind::TimedOut.into()),
            }
        }
    }

    enum Command {
        SetHotkey(Hotkey, SyncSender<Result<(), HotkeyError>>),
        PauseIn(Vec<String>),
        FollowFront(bool),
        AskAbout(Subject),
        LookAgain,
        Stop,
    }

    /// Controls the desktop thread. Dropping it removes the hotkey and the tray icon.
    pub struct Desktop {
        window: isize,
        commands: Sender<Command>,
        thread: Option<JoinHandle<()>>,
    }

    impl Desktop {
        pub fn start(events: impl Fn(DesktopEvent) + Send + 'static) -> io::Result<Desktop> {
            let (commands, received) = mpsc::channel();
            let (ready, started) = mpsc::sync_channel(1);
            let thread = thread::Builder::new()
                .name("desktop".to_owned())
                .spawn(move || match State::create(Box::new(events), received) {
                    Ok(window) => {
                        if ready.send(Ok(window.0 as isize)).is_ok() {
                            run_messages();
                        }
                    }
                    Err(e) => {
                        // The caller only goes away together with the whole program.
                        ready.send(Err(e)).ok();
                    }
                })?;
            let window = started
                .recv()
                .map_err(|_| io::Error::other("the desktop thread ended early"))??;
            Ok(Desktop {
                window,
                commands,
                thread: Some(thread),
            })
        }

        /// Replaces the hotkey. The old one stays in use if the new one is taken.
        pub fn set_hotkey(&self, hotkey: Hotkey) -> Result<(), HotkeyError> {
            let (reply, answer) = mpsc::sync_channel(1);
            self.send(Command::SetHotkey(hotkey, reply));
            answer.recv().unwrap_or_else(|_| {
                Err(HotkeyError::Failed(hotkey, "the program is closing".into()))
            })
        }

        /// Gives the key back to these programs while they are in front.
        pub fn pause_in(&self, apps: Vec<String>) {
            self.send(Command::PauseIn(apps));
        }

        /// Tells when a program or the desktop comes to the front, starting with how it is now.
        pub fn follow_front(&self, is_wanted: bool) {
            self.send(Command::FollowFront(is_wanted));
        }

        /// Shows a menu at the mouse pointer.
        pub fn ask_about(&self, subject: Subject) {
            self.send(Command::AskAbout(subject));
        }

        /// Looks at what is in front once more in a moment. Own windows aren't watched.
        pub fn look_again(&self) {
            self.send(Command::LookAgain);
        }

        fn send(&self, command: Command) {
            if self.commands.send(command).is_ok() {
                let window = HWND(self.window as *mut c_void);
                // SAFETY: posting to a window that no longer exists only returns an error.
                unsafe { PostMessageW(Some(window), WM_COMMANDS, WPARAM(0), LPARAM(0)) }.ok();
            }
        }
    }

    impl Drop for Desktop {
        fn drop(&mut self) {
            self.send(Command::Stop);
            // The program may end right after this, and the tray icon has to be gone by then. That
            // thread never waits for this one, and a panic there has nothing left to break.
            if let Some(thread) = self.thread.take() {
                thread.join().ok();
            }
        }
    }

    thread_local! {
        static STATE: OnceCell<Rc<State>> = const { OnceCell::new() };
    }

    /// Lives on the desktop thread. Menus run nested message loops, so nothing here may stay
    /// borrowed while Windows is called.
    struct State {
        window: HWND,
        events: Box<dyn Fn(DesktopEvent)>,
        commands: Receiver<Command>,
        taskbar_created: u32,
        hotkey: Cell<Option<Hotkey>>,
        is_registered: Cell<bool>,
        /// Another program took the hotkey, which has been reported.
        is_lost: Cell<bool>,
        paused_apps: RefCell<Vec<String>>,
        follows_front: Cell<bool>,
        hooks: RefCell<Vec<(u32, HWINEVENTHOOK)>>,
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

    impl State {
        fn create(
            events: Box<dyn Fn(DesktopEvent)>,
            commands: Receiver<Command>,
        ) -> io::Result<HWND> {
            let instance = instance()?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            // SAFETY: the class and its procedure live as long as the program. The window is
            // never shown. It isn't message-only, because those don't receive broadcasts.
            let (window, taskbar_created) = unsafe {
                RegisterClassW(&raw const class);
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
                    Some(instance),
                    None,
                )?;
                (window, RegisterWindowMessageW(w!("TaskbarCreated")))
            };
            let state = Rc::new(State {
                window,
                events,
                commands,
                taskbar_created,
                hotkey: Cell::new(None),
                is_registered: Cell::new(false),
                is_lost: Cell::new(false),
                paused_apps: RefCell::default(),
                follows_front: Cell::new(false),
                hooks: RefCell::default(),
            });
            state.add_tray_icon();
            STATE.with(|slot| slot.set(state)).ok();
            Ok(window)
        }

        fn handle(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
            match message {
                WM_HOTKEY | WM_SHOW => (self.events)(DesktopEvent::Show),
                WM_LEAVE => (self.events)(DesktopEvent::Quit),
                WM_COMMANDS => self.run_commands(),
                WM_TRAY => match lparam.0 as u32 {
                    WM_LBUTTONUP => (self.events)(DesktopEvent::Show),
                    WM_RBUTTONUP | WM_CONTEXTMENU => self.show_menu(),
                    _ => {}
                },
                WM_TIMER => {
                    // SAFETY: the timer belongs to this window.
                    unsafe { KillTimer(Some(self.window), LOOK_AGAIN) }.ok();
                    self.follow_foreground();
                }
                WM_POWERBROADCAST => {
                    match wparam.0 as u32 {
                        PBT_APMPOWERSTATUSCHANGE => (self.events)(DesktopEvent::PowerChanged),
                        PBT_APMRESUMEAUTOMATIC => (self.events)(DesktopEvent::TimeChanged),
                        _ => {}
                    }
                    return false;
                }
                WM_TIMECHANGE => (self.events)(DesktopEvent::TimeChanged),
                WM_SETTINGCHANGE if wparam.0 == SPI_SETDESKWALLPAPER.0 as usize => {
                    (self.events)(DesktopEvent::WallpaperChanged);
                    return false;
                }
                WM_SETTINGCHANGE
                | WM_SYSCOLORCHANGE
                | WM_DWMCOLORIZATIONCOLORCHANGED
                | WM_DISPLAYCHANGE => {
                    (self.events)(DesktopEvent::PreferencesChanged);
                    return false;
                }
                WM_DESTROY => {
                    self.unregister();
                    self.set_hook(EVENT_SYSTEM_FOREGROUND, false);
                    self.set_hook(EVENT_SYSTEM_MINIMIZESTART, false);
                    self.remove_tray_icon();
                    // SAFETY: ends the message loop of this thread.
                    unsafe { PostQuitMessage(0) };
                }
                // Explorer restarted and lost all tray icons.
                _ if message == self.taskbar_created => self.add_tray_icon(),
                _ => return false,
            }
            true
        }

        fn run_commands(&self) {
            while let Ok(command) = self.commands.try_recv() {
                match command {
                    Command::SetHotkey(hotkey, reply) => {
                        // A caller that stopped waiting doesn't need the answer.
                        reply.send(self.set_hotkey(hotkey)).ok();
                    }
                    Command::PauseIn(apps) => {
                        if self.paused_apps.replace(apps) != *self.paused_apps.borrow() {
                            self.is_lost.set(false);
                        }
                        self.follow_foreground();
                    }
                    Command::FollowFront(is_wanted) => {
                        self.follows_front.set(is_wanted);
                        self.follow_foreground();
                    }
                    Command::AskAbout(subject) => self.show_menu_of(subject),
                    Command::LookAgain => self.look_again(),
                    Command::Stop => {
                        // SAFETY: the window belongs to this thread and is destroyed once.
                        unsafe { DestroyWindow(self.window) }.ok();
                    }
                }
            }
        }

        fn set_hotkey(&self, hotkey: Hotkey) -> Result<(), HotkeyError> {
            let hotkey = hotkey.checked()?;
            self.unregister();
            let previous = self.hotkey.replace(Some(hotkey));
            let result = self.register();
            if result.is_err() {
                // Without another one, this one is taken as soon as it is free. The caller already
                // tells about it.
                self.is_lost.set(previous.is_none());
                self.hotkey.set(previous.or(Some(hotkey)));
            }
            self.follow_foreground();
            result
        }

        fn register(&self) -> Result<(), HotkeyError> {
            let Some(hotkey) = self.hotkey.get().filter(|_| !self.is_registered.get()) else {
                return Ok(());
            };
            let (modifiers, key) = codes(hotkey);
            // SAFETY: the window belongs to this thread.
            unsafe { RegisterHotKey(Some(self.window), HOTKEY_ID, modifiers, key) }.map_err(
                |e| match WIN32_ERROR::from_error(&e) {
                    Some(ERROR_HOTKEY_ALREADY_REGISTERED) => HotkeyError::Taken(hotkey),
                    _ => HotkeyError::Failed(hotkey, e.message()),
                },
            )?;
            self.is_registered.set(true);
            Ok(())
        }

        fn unregister(&self) {
            if self.is_registered.replace(false) {
                // SAFETY: this thread registered the hotkey for its own window.
                unsafe { UnregisterHotKey(Some(self.window), HOTKEY_ID) }.ok();
            }
        }

        /// Gives up the hotkey in front of a paused program and takes it back afterwards.
        fn follow_foreground(&self) {
            let is_paused = {
                let apps = self.paused_apps.borrow();
                !apps.is_empty()
                    && foreground_program().is_some_and(|program| is_paused_in(&program, &apps))
            };
            if self.follows_front.get()
                && let Some((window, is_app)) = front()
            {
                let window = Handle(window.0 as isize);
                (self.events)(DesktopEvent::FrontChanged { window, is_app });
            }
            if is_paused {
                self.unregister();
            } else {
                self.reclaim();
            }
            // A lost hotkey may be free again once another window is in front.
            let has_paused_apps = !self.paused_apps.borrow().is_empty();
            let follows_front = self.follows_front.get();
            self.set_hook(
                EVENT_SYSTEM_FOREGROUND,
                self.is_lost.get() || follows_front || has_paused_apps,
            );
            self.set_hook(EVENT_SYSTEM_MINIMIZESTART, follows_front);
        }

        /// Nothing else has to come to the front after the last program was minimised.
        fn look_again(&self) {
            // SAFETY: the window belongs to this thread.
            unsafe { SetTimer(Some(self.window), LOOK_AGAIN, LOOK_AGAIN_MS, None) };
        }

        /// Reports a lost hotkey once, although it is tried again with every window change.
        fn reclaim(&self) {
            match self.register() {
                Ok(()) => self.is_lost.set(false),
                Err(lost) if !self.is_lost.replace(true) => {
                    (self.events)(DesktopEvent::HotkeyLost(lost));
                }
                Err(_) => {}
            }
        }

        /// Watches which window is in front. This only receives notifications and doesn't load
        /// anything into other programs.
        fn set_hook(&self, event: u32, is_wanted: bool) {
            let mut hooks = self.hooks.borrow_mut();
            let known = hooks.iter().position(|(known, _)| *known == event);
            match known {
                None if is_wanted => {
                    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                    // SAFETY: the callback lives as long as the program and runs on this thread.
                    let hook = unsafe {
                        SetWinEventHook(event, event, None, Some(on_foreground), 0, 0, flags)
                    };
                    if !hook.is_invalid() {
                        hooks.push((event, hook));
                    }
                }
                Some(index) if !is_wanted => {
                    let (_, hook) = hooks.swap_remove(index);
                    // SAFETY: installed by this thread and removed once.
                    unsafe { UnhookWinEvent(hook) }.ok().ok();
                }
                _ => {}
            }
        }

        fn tray_data(&self) -> NOTIFYICONDATAW {
            NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.window,
                uID: TRAY_ID,
                ..Default::default()
            }
        }

        fn add_tray_icon(&self) {
            let mut data = self.tray_data();
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = WM_TRAY;
            data.hIcon = app_icon();
            for (unit, slot) in DISPLAY_NAME.encode_utf16().zip(&mut data.szTip) {
                *slot = unit;
            }
            // SAFETY: `data` is initialized. Without a taskbar this fails, and the broadcast
            // that announces a new one brings the icon back.
            unsafe { Shell_NotifyIconW(NIM_ADD, &raw const data) }
                .ok()
                .ok();
        }

        fn remove_tray_icon(&self) {
            let data = self.tray_data();
            // SAFETY: `data` names the icon added above.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) }
                .ok()
                .ok();
        }

        fn show_menu(&self) {
            let items = [
                (MENU_OPEN, w!("Search")),
                (MENU_SETTINGS, w!("Settings")),
                (MENU_QUIT, w!("Quit")),
            ];
            self.offer(&items);
        }

        fn show_menu_of(&self, subject: Subject) {
            let has_chosen_window = match subject {
                Subject::Activity => self.offer(&[(MENU_HIDE, w!("Hide this activity"))]),
                Subject::Widget => self.offer(&[
                    (MENU_REMOVE, w!("Remove widget")),
                    (MENU_SETTINGS, w!("Settings")),
                ]),
            } == Some(MENU_SETTINGS);
            // SAFETY: takes no arguments.
            if !has_chosen_window && unsafe { GetForegroundWindow() } == self.window {
                (self.events)(DesktopEvent::MenuClosed);
            }
        }

        /// Reports and returns what was chosen.
        fn offer(&self, items: &[(usize, PCWSTR)]) -> Option<usize> {
            let chosen = self.choose_from_menu(items);
            match chosen {
                Some(MENU_OPEN) => (self.events)(DesktopEvent::Show),
                Some(MENU_SETTINGS) => (self.events)(DesktopEvent::OpenSettings),
                Some(MENU_QUIT) => (self.events)(DesktopEvent::Quit),
                Some(MENU_HIDE) => (self.events)(DesktopEvent::HideActivity),
                Some(MENU_REMOVE) => (self.events)(DesktopEvent::RemoveWidget),
                _ => {}
            }
            chosen
        }

        /// Quitting is set apart from the rest.
        fn choose_from_menu(&self, items: &[(usize, PCWSTR)]) -> Option<usize> {
            let mut cursor = POINT::default();
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            // SAFETY: the menu is created, shown and destroyed here. The window has to be in
            // front, or the menu wouldn't close when the user clicks elsewhere.
            unsafe {
                let menu = CreatePopupMenu().ok()?;
                for (id, label) in items {
                    if *id == MENU_QUIT {
                        AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()).ok()?;
                    }
                    AppendMenuW(menu, MF_STRING, *id, *label).ok()?;
                }
                GetCursorPos(&raw mut cursor).ok()?;
                SetForegroundWindow(self.window).ok().ok();
                let chosen =
                    TrackPopupMenu(menu, flags, cursor.x, cursor.y, None, self.window, None);
                DestroyMenu(menu).ok()?;
                usize::try_from(chosen.0).ok()
            }
        }
    }

    extern "system" fn on_message(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let state = STATE.with(|slot| slot.get().cloned());
        if state.is_some_and(|state| state.handle(message, wparam, lparam)) {
            return LRESULT(0);
        }
        // SAFETY: passes on exactly what Windows sent.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    extern "system" fn on_foreground(
        _: HWINEVENTHOOK,
        event: u32,
        _: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        let Some(state) = STATE.with(|slot| slot.get().cloned()) else {
            return;
        };
        if event == EVENT_SYSTEM_MINIMIZESTART {
            state.look_again();
        } else {
            state.follow_foreground();
        }
    }

    fn instance() -> io::Result<HINSTANCE> {
        // SAFETY: without a name this returns the program itself, which is never unloaded.
        Ok(unsafe { GetModuleHandleW(None) }?.into())
    }

    pub fn app_icon() -> HICON {
        let Ok(instance) = instance() else {
            return HICON::default();
        };
        // SAFETY: resource ids are passed in place of a name, as Windows documents. Shared icons
        // don't have to be destroyed.
        unsafe {
            let side = GetSystemMetrics(SM_CXSMICON);
            let name = PCWSTR(APP_ICON as usize as *const u16);
            LoadImageW(Some(instance), name, IMAGE_ICON, side, side, LR_SHARED)
                .map(|icon| HICON(icon.0))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default()
        }
    }

    fn foreground_program() -> Option<String> {
        // SAFETY: takes no arguments.
        program_of(unsafe { GetForegroundWindow() })
    }

    fn codes(hotkey: Hotkey) -> (HOT_KEY_MODIFIERS, u32) {
        let mut modifiers = MOD_NOREPEAT;
        for (held, modifier) in [
            (hotkey.control, MOD_CONTROL),
            (hotkey.alt, MOD_ALT),
            (hotkey.shift, MOD_SHIFT),
            (hotkey.windows, MOD_WIN),
        ] {
            if held {
                modifiers |= modifier;
            }
        }
        let key = match hotkey.key {
            Key::Space => u32::from(VK_SPACE.0),
            Key::Enter => u32::from(VK_RETURN.0),
            Key::Backquote => u32::from(VK_OEM_3.0),
            // Letters and digits use their ASCII codes.
            Key::Character(c) => u32::from(c),
            Key::Function(number) => u32::from(VK_F1.0) + u32::from(number) - 1,
        };
        (modifiers, key)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::Duration;

        #[test]
        fn a_taken_hotkey_is_reported_and_the_old_one_kept() {
            let unusual: Hotkey = "Ctrl+Alt+Shift+F22".parse().unwrap();
            let other: Hotkey = "Ctrl+Alt+Shift+F23".parse().unwrap();
            let first = Desktop::start(|_| {}).unwrap();
            let second = Desktop::start(|_| {}).unwrap();
            assert_eq!(first.set_hotkey(unusual), Ok(()));
            assert_eq!(second.set_hotkey(other), Ok(()));
            assert_eq!(second.set_hotkey(unusual), Err(HotkeyError::Taken(unusual)));
            assert_eq!(first.set_hotkey(other), Err(HotkeyError::Taken(other)));
            drop(first);
            let freed = (0..100).any(|_| {
                thread::sleep(Duration::from_millis(20));
                second.set_hotkey(unusual).is_ok()
            });
            assert!(freed);
        }

        #[test]
        fn a_hotkey_that_was_taken_at_the_start_is_used_once_it_is_free() {
            let wanted: Hotkey = "Ctrl+Alt+Shift+F21".parse().unwrap();
            let [first, second, third] = [(); 3].map(|()| Desktop::start(|_| {}).unwrap());
            assert_eq!(first.set_hotkey(wanted), Ok(()));
            assert_eq!(second.set_hotkey(wanted), Err(HotkeyError::Taken(wanted)));
            drop(first);
            // Makes it look again, as another window in front does.
            second.pause_in(Vec::new());
            // Commands are handled in order, and this one changes nothing.
            let reserved = Hotkey {
                key: Key::Function(4),
                ..Hotkey::default()
            };
            assert_eq!(
                second.set_hotkey(reserved),
                Err(HotkeyError::Reserved(reserved))
            );
            assert_eq!(third.set_hotkey(wanted), Err(HotkeyError::Taken(wanted)));
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::{DesktopEvent, Subject};
    use crate::hotkey::{Hotkey, HotkeyError};
    use std::io;

    /// Does nothing outside Windows.
    pub struct Desktop;

    impl Desktop {
        pub fn start(_: impl Fn(DesktopEvent) + Send + 'static) -> io::Result<Desktop> {
            Ok(Desktop)
        }

        pub fn set_hotkey(&self, hotkey: Hotkey) -> Result<(), HotkeyError> {
            hotkey.checked().map(drop)
        }

        pub fn pause_in(&self, _: Vec<String>) {}

        pub fn follow_front(&self, _: bool) {}

        pub fn ask_about(&self, _: Subject) {}

        pub fn look_again(&self) {}
    }

    pub fn is_only_instance() -> bool {
        true
    }

    pub fn quit_running_copy() -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_programs_are_found_by_name() {
        let paused = ["Ableton Live 12 Suite.exe".to_owned(), "discord".to_owned()];
        for program in [
            r"C:\Program Files\Ableton\ableton live 12 suite.exe",
            r"C:\Users\me\Discord.exe",
        ] {
            assert!(is_paused_in(program, &paused), "{program}");
        }
        for program in ["", r"C:\Discord\other.exe", "discordish.exe"] {
            assert!(!is_paused_in(program, &paused), "{program}");
        }
    }
}
