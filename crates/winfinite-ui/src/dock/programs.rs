//! Which programs have a button on the dock, in which order, and what a click does.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use winfinite_platform::programs::{Pinned, Program, Window, explorer};
use winfinite_platform::window::Handle;

const LONGEST_TEXT: usize = 1024;

/// A program that keeps its button while it isn't running.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pin {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub path: String,
    /// Starts the program with the options that it was pinned with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<PathBuf>,
}

impl Pin {
    pub fn new(name: String, program: Program) -> Pin {
        Pin {
            name,
            id: program.id,
            path: program.path,
            link: None,
        }
    }

    pub fn program(&self) -> Program {
        Program {
            id: self.id.clone(),
            path: self.path.clone(),
        }
    }

    pub fn is_usable(&self) -> bool {
        let link = self.link.as_ref().map_or(0, |link| link.as_os_str().len());
        let lengths = [
            self.name.len(),
            self.id.as_ref().map_or(0, String::len),
            self.path.len(),
            link,
        ];
        self.program().is_known() && lengths.into_iter().all(|length| length <= LONGEST_TEXT)
    }
}

impl From<Pinned> for Pin {
    fn from(pinned: Pinned) -> Pin {
        Pin {
            link: Some(pinned.link),
            ..Pin::new(pinned.name, pinned.program)
        }
    }
}

/// The first pins: those of the taskbar, or two that every computer has.
pub fn first_pins(taskbar: Vec<Pinned>) -> Vec<Pin> {
    let pins: Vec<Pin> = taskbar
        .into_iter()
        .map(Pin::from)
        .filter(Pin::is_usable)
        .collect();
    if !pins.is_empty() {
        return pins;
    }
    let edge = Program {
        id: Some("MSEdge".to_owned()),
        path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".to_owned(),
    };
    vec![
        Pin::new("File Explorer".to_owned(), explorer()),
        Pin::new("Microsoft Edge".to_owned(), edge),
    ]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    pub program: Program,
    pub name: String,
    pub link: Option<PathBuf>,
    pub is_pinned: bool,
    pub windows: Vec<Handle>,
}

impl Button {
    /// Finds it again after others came or went.
    pub fn key(&self) -> String {
        key(&self.program)
    }
}

pub fn key(program: &Program) -> String {
    let key = program.id.as_ref().unwrap_or(&program.path);
    key.to_lowercase()
}

/// The pinned programs first, and then the others in the order in which they were opened.
pub fn buttons(pins: &[Pin], open: &[Window], names: &BTreeMap<String, String>) -> Vec<Button> {
    let pinned = pins.iter().map(|pin| Button {
        program: pin.program(),
        name: pin.name.clone(),
        link: pin.link.clone(),
        is_pinned: true,
        windows: Vec::new(),
    });
    let mut buttons: Vec<Button> = pinned.collect();
    for window in open {
        if let Some(index) = find(&buttons, &window.program) {
            buttons[index].windows.push(window.handle);
        } else {
            buttons.push(Button {
                name: names
                    .get(&key(&window.program))
                    .cloned()
                    .unwrap_or_else(|| file_name(&window.program.path)),
                program: window.program.clone(),
                link: None,
                is_pinned: false,
                windows: vec![window.handle],
            });
        }
    }
    buttons
}

/// Several buttons can match by their file. The one with the same id is meant then.
fn find(buttons: &[Button], program: &Program) -> Option<usize> {
    let has_same_id = |button: &Button| program.id.is_some() && button.program.id == program.id;
    let exact = buttons.iter().position(has_same_id);
    exact.or_else(|| {
        buttons
            .iter()
            .position(|button| button.program.is_same(program))
    })
}

/// Shown until the real name is known.
fn file_name(path: &str) -> String {
    let name = path.rsplit('\\').next().unwrap_or(path);
    let end = name.len().saturating_sub(4);
    match name.get(end..) {
        Some(ending) if ending.eq_ignore_ascii_case(".exe") => name[..end].to_owned(),
        _ => name.to_owned(),
    }
}

/// What a click on a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Start,
    Show(Handle),
    Minimise(Handle),
    /// There are several windows.
    Choose,
}

pub fn click(
    button: &Button,
    front: Option<Handle>,
    is_minimised: impl Fn(Handle) -> bool,
) -> Click {
    match button.windows[..] {
        [] => Click::Start,
        [window] if front == Some(window) && !is_minimised(window) => Click::Minimise(window),
        [window] => Click::Show(window),
        _ => Click::Choose,
    }
}

/// Moves a pin to where another one is.
pub fn move_pin(pins: &mut Vec<Pin>, from: usize, to: usize) -> bool {
    if from == to || from >= pins.len() || to >= pins.len() {
        return false;
    }
    let pin = pins.remove(from);
    pins.insert(to, pin);
    true
}

/// Adds the program to the pinned ones, or removes it.
pub fn toggle_pin(pins: &mut Vec<Pin>, button: &Button) {
    if button.is_pinned {
        pins.retain(|pin| pin.program() != button.program);
    } else {
        pins.push(Pin::new(button.name.clone(), button.program.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(id: &str, path: &str) -> Program {
        Program {
            id: (!id.is_empty()).then(|| id.to_owned()),
            path: path.to_owned(),
        }
    }

    fn window(handle: isize, id: &str, path: &str) -> Window {
        Window {
            handle: Handle(handle),
            program: program(id, path),
        }
    }

    fn pin(name: &str, id: &str, path: &str) -> Pin {
        Pin::new(name.to_owned(), program(id, path))
    }

    const CHROME: &str = r"C:\chrome.exe";
    const NOTES: &str = r"C:\notes.exe";

    #[test]
    fn pinned_programs_come_first_and_windows_are_grouped() {
        let pins = [
            pin("Chrome", "Chrome", CHROME),
            pin("Files", "", r"C:\f.exe"),
        ];
        let open = [
            window(1, "", NOTES),
            window(2, "Chrome", CHROME),
            window(3, "Mail", CHROME),
            window(4, "", CHROME),
            window(5, "", NOTES),
        ];
        let names = BTreeMap::from([("mail".to_owned(), "Mail".to_owned())]);
        let buttons = buttons(&pins, &open, &names);
        let seen: Vec<_> = buttons
            .iter()
            .map(|button| {
                let windows: Vec<isize> = button.windows.iter().map(|window| window.0).collect();
                (button.name.as_str(), button.is_pinned, windows)
            })
            .collect();
        let expected = [
            ("Chrome", true, vec![2, 4]),
            ("Files", true, vec![]),
            ("notes", false, vec![1, 5]),
            ("Mail", false, vec![3]),
        ];
        assert_eq!(seen, expected);
    }

    #[test]
    fn a_web_app_goes_to_its_own_pin() {
        let pins = [pin("Browser", "", CHROME), pin("Mail", "Mail", CHROME)];
        let open = [window(1, "Mail", CHROME), window(2, "", CHROME)];
        let buttons = buttons(&pins, &open, &BTreeMap::new());
        assert_eq!(buttons[0].windows, [Handle(2)]);
        assert_eq!(buttons[1].windows, [Handle(1)]);
    }

    #[test]
    fn a_click_starts_shows_minimises_or_asks() {
        let button = |windows: &[isize]| Button {
            program: program("", NOTES),
            name: String::new(),
            link: None,
            is_pinned: false,
            windows: windows.iter().copied().map(Handle).collect(),
        };
        let one = Some(Handle(1));
        let is_open = |_| false;
        assert_eq!(click(&button(&[]), one, is_open), Click::Start);
        assert_eq!(
            click(&button(&[1]), one, is_open),
            Click::Minimise(Handle(1))
        );
        assert_eq!(click(&button(&[1]), None, is_open), Click::Show(Handle(1)));
        // Windows may still call it the one in front.
        assert_eq!(click(&button(&[1]), one, |_| true), Click::Show(Handle(1)));
        assert_eq!(click(&button(&[1, 2]), one, is_open), Click::Choose);
    }

    #[test]
    fn pins_are_moved_added_and_removed() {
        let mut pins = vec![pin("a", "a", ""), pin("b", "b", ""), pin("c", "c", "")];
        let names = |pins: &[Pin]| pins.iter().map(|pin| pin.name.clone()).collect::<String>();
        assert!(move_pin(&mut pins, 0, 2));
        assert_eq!(names(&pins), "bca");
        assert!(move_pin(&mut pins, 2, 0));
        assert_eq!(names(&pins), "abc");
        assert!(!move_pin(&mut pins, 1, 1) && !move_pin(&mut pins, 0, 3));
        let open = [window(1, "d", "")];
        let shown = buttons(
            &pins,
            &open,
            &BTreeMap::from([("d".to_owned(), "d".to_owned())]),
        );
        toggle_pin(&mut pins, &shown[3]);
        assert_eq!(names(&pins), "abcd");
        toggle_pin(&mut pins, &shown[1]);
        assert_eq!(names(&pins), "acd");
    }

    #[test]
    fn without_pins_there_are_two_programs() {
        assert_eq!(first_pins(Vec::new()).len(), 2);
        let unknown = Pinned::default();
        assert_eq!(first_pins(vec![unknown]).len(), 2);
        let known = Pinned {
            name: "Notes".to_owned(),
            program: program("", NOTES),
            link: PathBuf::from(r"C:\Notes.lnk"),
        };
        let pins = first_pins(vec![known]);
        assert_eq!(pins[0].link, Some(PathBuf::from(r"C:\Notes.lnk")));
    }

    #[test]
    fn files_give_a_name_for_the_start() {
        assert_eq!(file_name(NOTES), "notes");
        assert_eq!(file_name("ü"), "ü");
        assert_eq!(file_name(r"C:\a\tool.EXE"), "tool");
    }
}
