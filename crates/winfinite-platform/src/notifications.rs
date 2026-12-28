//! The notifications in Windows' own notification centre. Nothing of them is stored or logged.

use crate::media::clean_to;
use std::cmp::Reverse;
use std::time::{Duration, SystemTime};

/// Programs can send as many as they like.
#[cfg_attr(not(windows), allow(dead_code))]
const MOST: usize = 100;
#[cfg_attr(not(windows), allow(dead_code))]
const MOST_LINES: usize = 5;
#[cfg_attr(not(windows), allow(dead_code))]
const LONGEST_TITLE: usize = 200;
#[cfg_attr(not(windows), allow(dead_code))]
const LONGEST_TEXT: usize = 500;
#[cfg_attr(not(windows), allow(dead_code))]
const SECOND_CHANCES: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: u32,
    pub app: String,
    /// Opens the program, as in `shell:AppsFolder\<app_id>`.
    pub app_id: String,
    pub title: String,
    pub text: String,
    pub arrived: SystemTime,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Access {
    /// This Windows doesn't let us, or its notification service doesn't answer. That can change.
    #[default]
    Missing,
    /// Windows hasn't asked the person yet.
    Unasked,
    Denied,
    Allowed,
}

/// Newest first, without those of this program.
#[cfg_attr(not(windows), allow(dead_code))]
fn arrange(mut notices: Vec<Notice>, own: Option<&str>) -> Vec<Notice> {
    notices.retain(|notice| Some(notice.app_id.as_str()) != own);
    notices.sort_by_key(|notice| Reverse((notice.arrived, notice.id)));
    notices.truncate(MOST);
    notices
}

/// Whether a notification needn't be read again. A program that is just starting or updating can
/// leave gaps at first, and some notifications really have no text.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_settled(notice: &Notice, now: SystemTime) -> bool {
    let has_gaps = notice.title.is_empty() || notice.app_id.is_empty();
    let age = now.duration_since(notice.arrived).unwrap_or_default();
    !has_gaps || age > SECOND_CHANCES
}

/// The first line is the title. The others become one.
#[cfg_attr(not(windows), allow(dead_code))]
fn title_and_text(lines: impl IntoIterator<Item = String>) -> (String, String) {
    let mut lines = lines
        .into_iter()
        .take(MOST_LINES)
        .map(|line| clean_to(&line, LONGEST_TEXT))
        .filter(|line| !line.is_empty());
    let title = clean_to(&lines.next().unwrap_or_default(), LONGEST_TITLE);
    let text = lines.collect::<Vec<_>>().join(" ");
    (title, clean_to(&text, LONGEST_TEXT))
}

pub use system::Notifications;

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{Access, MOST_LINES, Notice, arrange, is_settled, title_and_text};
    use crate::com::Com;
    use crate::media::{clean_to, wait};
    use std::collections::HashMap;
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, SystemTime};
    use std::{io, mem, thread};
    use windows::UI::Notifications::Management::{
        UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Status,
    };
    use windows::UI::Notifications::{
        KnownNotificationBindings, NotificationKinds, UserNotification,
    };
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::Storage::Packaging::Appx::GetCurrentApplicationUserModelId;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, PWSTR, Result, w};

    const PAUSE: Duration = Duration::from_secs(2);
    /// Windows removes notifications a moment after it was asked to.
    const SETTLE: Duration = Duration::from_millis(200);
    const LONGEST_NAME: usize = 200;
    /// How many looks can fail before that is reported. The service may be starting again.
    const PATIENCE: u32 = 4;

    enum Signal {
        Look,
        Remove(u32),
        /// All that arrived until then.
        Clear(SystemTime),
        End,
    }

    /// Follows the notifications until it is dropped. That means asking Windows every 2 seconds, and
    /// with 50 of them each time takes about 50 ms of processor time, so it should only live while
    /// someone wants them. Windows doesn't report changes to ordinary programs, and on Windows 11
    /// 25H2 its own notification service crashes if one with a package asks for that.
    pub struct Notifications {
        sender: Sender<Signal>,
        /// When the newest one arrived that was reported.
        newest: Newest,
    }

    type Newest = Arc<Mutex<Option<SystemTime>>>;

    impl Notifications {
        /// Reports the newest first, now and after each change.
        pub fn start(
            report: impl Fn(Access, Vec<Notice>) + Send + 'static,
        ) -> io::Result<Notifications> {
            let (sender, signals) = channel();
            let newest = Newest::default();
            let reported = Arc::clone(&newest);
            thread::Builder::new()
                .name("notifications".to_owned())
                .spawn(move || {
                    follow(&signals, &|access, notices| {
                        *reported.lock().unwrap_or_else(PoisonError::into_inner) =
                            notices.first().map(|notice| notice.arrived);
                        report(access, notices);
                    });
                })?;
            Ok(Notifications { sender, newest })
        }

        /// Lets Windows ask the person for access. It never asks for ordinary programs, so then its
        /// settings open, where the person can allow it.
        pub fn ask(&self) {
            let sender = self.sender.clone();
            // An answer can take as long as the person likes.
            thread::Builder::new()
                .name("notification access".to_owned())
                .spawn(move || {
                    ask();
                    sender.send(Signal::Look).ok();
                })
                .ok();
        }

        pub fn remove(&self, id: u32) {
            self.sender.send(Signal::Remove(id)).ok();
        }

        /// Removes all except those that arrived after the last report, which nobody has seen.
        pub fn clear(&self) {
            let newest = *self.newest.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(newest) = newest {
                self.sender.send(Signal::Clear(newest)).ok();
            }
        }
    }

    impl Drop for Notifications {
        fn drop(&mut self) {
            self.sender.send(Signal::End).ok();
        }
    }

    fn ask() {
        if !request().is_ok_and(|answer| answer == Status::Allowed) {
            let page = w!("ms-settings:privacy-notifications");
            // SAFETY: the texts are constants.
            unsafe { ShellExecuteW(None, None, page, None, None, SW_SHOWNORMAL) };
        }
    }

    fn request() -> Result<Status> {
        let _com = Com::start_for_events()?;
        Listener::Current()?.RequestAccessAsync()?.join()
    }

    fn follow(signals: &Receiver<Signal>, report: &dyn Fn(Access, Vec<Notice>)) {
        let Ok(_com) = Com::start_for_events() else {
            return report(Access::Missing, Vec::new());
        };
        let own = own_id();
        let mut read = HashMap::new();
        let mut known = None;
        let mut failures = 0;
        let mut pause = PAUSE;
        loop {
            let look = look(&mut read);
            failures = if look.is_ok() { 0 } else { failures + 1 };
            let now = match look {
                Ok((access, notices)) => Some((access, arrange(notices, own.as_deref()))),
                Err(_) if known.is_none() || failures > PATIENCE => {
                    Some((Access::Missing, Vec::new()))
                }
                Err(_) => None,
            };
            if now.is_some() && now != known {
                known = now;
                if let Some((access, notices)) = &known {
                    report(*access, notices.clone());
                }
            }
            pause = match signals.recv_timeout(pause) {
                Err(RecvTimeoutError::Timeout) | Ok(Signal::Look) => PAUSE,
                Ok(Signal::Remove(id)) => {
                    // It may be gone already.
                    remove(id).ok();
                    SETTLE
                }
                Ok(Signal::Clear(newest)) => {
                    clear(newest).ok();
                    SETTLE
                }
                Ok(Signal::End) | Err(RecvTimeoutError::Disconnected) => return,
            };
        }
    }

    /// Reading the texts takes far longer than the list, so `read` keeps them for the next look.
    fn look(read: &mut HashMap<u32, Notice>) -> Result<(Access, Vec<Notice>)> {
        let listener = Listener::Current()?;
        let access = match listener.GetAccessStatus()? {
            Status::Allowed => Access::Allowed,
            Status::Denied => Access::Denied,
            _ => Access::Unasked,
        };
        if access != Access::Allowed {
            read.clear();
            return Ok((access, Vec::new()));
        }
        let now = SystemTime::now();
        let mut before = mem::take(read);
        for held in wait(listener.GetNotificationsAsync(NotificationKinds::Toast))? {
            let id = held.Id()?;
            let arrived = arrived(&held);
            let notice = match before.remove(&id) {
                Some(notice) if notice.arrived == arrived && is_settled(&notice, now) => notice,
                _ => read_one(&held, id, arrived),
            };
            read.insert(id, notice);
        }
        Ok((access, read.values().cloned().collect()))
    }

    fn remove(id: u32) -> Result<()> {
        Listener::Current()?.RemoveNotification(id)
    }

    fn clear(newest: SystemTime) -> Result<()> {
        let listener = Listener::Current()?;
        for held in wait(listener.GetNotificationsAsync(NotificationKinds::Toast))? {
            if arrived(&held) <= newest {
                // One that is gone already is no reason to keep the others.
                held.Id()
                    .and_then(|id| listener.RemoveNotification(id))
                    .ok();
            }
        }
        Ok(())
    }

    fn arrived(held: &UserNotification) -> SystemTime {
        let time = held.CreationTime().ok();
        time.and_then(|time| SystemTime::try_from(time).ok())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    }

    fn read_one(held: &UserNotification, id: u32, arrived: SystemTime) -> Notice {
        // Some have only a picture.
        let (title, text) = title_and_text(lines(held).unwrap_or_default());
        // Unknown for programs that were removed.
        let app = held.AppInfo().ok();
        let app_id = app.as_ref().and_then(|app| app.AppUserModelId().ok());
        let name = app.and_then(|app| app.DisplayInfo().ok()?.DisplayName().ok());
        let short = |text: Option<HSTRING>| {
            clean_to(&text.unwrap_or_default().to_string_lossy(), LONGEST_NAME)
        };
        Notice {
            id,
            app: short(name),
            app_id: short(app_id),
            title,
            text,
            arrived,
        }
    }

    fn lines(held: &UserNotification) -> Result<Vec<String>> {
        let visual = held.Notification()?.Visual()?;
        let binding = visual
            .GetBinding(&KnownNotificationBindings::ToastGeneric()?)
            .or_else(|_| visual.Bindings()?.GetAt(0))?;
        let lines = binding.GetTextElements()?.into_iter().take(MOST_LINES);
        lines
            .map(|line| Ok(line.Text()?.to_string_lossy()))
            .collect()
    }

    /// Only programs with a package have one.
    fn own_id() -> Option<String> {
        const LONGEST: usize = 130;
        let mut id = [0; LONGEST];
        let mut size = LONGEST as u32;
        // SAFETY: Windows writes at most `size` characters to `id`.
        let result = unsafe {
            GetCurrentApplicationUserModelId(&raw mut size, Some(PWSTR(id.as_mut_ptr())))
        };
        let end = id.iter().position(|letter| *letter == 0)?;
        (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&id[..end]))
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Access, Notice};
    use std::io;

    pub struct Notifications;

    impl Notifications {
        pub fn start(
            report: impl Fn(Access, Vec<Notice>) + Send + 'static,
        ) -> io::Result<Notifications> {
            report(Access::Missing, Vec::new());
            Ok(Notifications)
        }

        pub fn ask(&self) {}

        pub fn remove(&self, _: u32) {}

        pub fn clear(&self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(id: u32, app_id: &str, seconds: u64) -> Notice {
        Notice {
            id,
            app: "Mail".to_owned(),
            app_id: app_id.to_owned(),
            title: "Anna".to_owned(),
            text: String::new(),
            arrived: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
        }
    }

    #[test]
    fn the_newest_come_first_and_our_own_stay_out() {
        let notices = vec![
            notice(1, "mail", 10),
            notice(2, "WinFinite_x!WinFinite", 40),
            notice(3, "chat", 30),
            notice(4, "chat", 30),
        ];
        let ids = |notices: Vec<Notice>| notices.iter().map(|notice| notice.id).collect::<Vec<_>>();
        assert_eq!(
            ids(arrange(notices, Some("WinFinite_x!WinFinite"))),
            [4, 3, 1]
        );
    }

    #[test]
    fn a_flood_leaves_only_the_newest() {
        let flood = (0..1000).map(|id| notice(id, "chat", id.into())).collect();
        let kept = arrange(flood, None);
        assert_eq!(kept.len(), MOST);
        assert_eq!(kept[0].id, 999);
    }

    #[test]
    fn the_first_line_is_the_title() {
        let texts = |lines: &[&str]| title_and_text(lines.iter().map(|line| (*line).to_owned()));
        let pair = |title: &str, text: &str| (title.to_owned(), text.to_owned());
        assert_eq!(
            texts(&[" Anna ", "", "Lunch?", "At 1"]),
            pair("Anna", "Lunch? At 1")
        );
        assert_eq!(texts(&["\u{202e}", "Anna"]), pair("Anna", ""));
        assert_eq!(texts(&[]), pair("", ""));
    }

    #[test]
    fn gaps_are_read_again_for_a_while() {
        let full = notice(1, "mail", 100);
        let gap = Notice {
            title: String::new(),
            ..full.clone()
        };
        assert!(is_settled(&full, full.arrived));
        assert!(!is_settled(&notice(1, "", 100), full.arrived));
        assert!(!is_settled(&gap, full.arrived + SECOND_CHANCES));
        assert!(is_settled(&gap, full.arrived + SECOND_CHANCES * 2));
        assert!(!is_settled(&gap, SystemTime::UNIX_EPOCH));
    }

    #[test]
    fn texts_are_limited_and_stay_on_one_line() {
        let long = "é".repeat(10_000);
        let (title, text) = title_and_text([long.clone(), long.clone(), long]);
        assert_eq!(title.chars().count(), LONGEST_TITLE);
        assert_eq!(text.chars().count(), LONGEST_TEXT);
        let (_, text) = title_and_text(["A".to_owned(), "B\nC\u{202e}D\u{7}".to_owned()]);
        assert_eq!(text, "B CD");
        assert_eq!(title_and_text(vec!["A".to_owned(); 50]).1, "A A A A");
    }
}
