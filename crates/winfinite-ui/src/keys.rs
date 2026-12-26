use crate::item::Command;
use iced::keyboard::key::{Named, Physical};
use iced::keyboard::{Key, Modifiers};

/// What a key press means in the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Escape,
    Step { down: bool },
    Page { down: bool },
    Run(Command),
    OpenSettings,
}

/// `None` leaves the key to the text field.
pub fn meaning(
    key: &Key,
    physical: Physical,
    modifiers: Modifiers,
    has_selection: bool,
) -> Option<Press> {
    let control = modifiers.command() && !modifiers.alt();
    let plain = !modifiers.command() && !modifiers.alt();
    if let Key::Named(named) = key {
        return match named {
            Named::Escape => Some(Press::Escape),
            Named::ArrowDown => Some(Press::Step { down: true }),
            Named::ArrowUp => Some(Press::Step { down: false }),
            Named::PageDown => Some(Press::Page { down: true }),
            Named::PageUp => Some(Press::Page { down: false }),
            Named::Enter if control && modifiers.shift() => {
                Some(Press::Run(Command::RunAsAdministrator))
            }
            Named::Enter if control => Some(Press::Run(Command::Reveal)),
            Named::Enter if plain => Some(Press::Run(Command::Open)),
            _ => None,
        };
    }
    if !control || modifiers.shift() {
        return None;
    }
    // Also finds the letter on keyboards for other scripts.
    match key.to_latin(physical)? {
        'c' if !has_selection => Some(Press::Run(Command::CopyPath)),
        't' => Some(Press::Run(Command::Terminal)),
        ',' => Some(Press::OpenSettings),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::key::Code;

    fn letter(c: &str) -> Key {
        Key::Character(c.into())
    }

    #[test]
    fn shortcuts_do_not_get_in_the_way_of_typing() {
        let press = |key: Key, code, modifiers, has_selection| {
            meaning(&key, Physical::Code(code), modifiers, has_selection)
        };
        let none = Modifiers::empty();
        let control = Modifiers::COMMAND;
        let copy = Some(Press::Run(Command::CopyPath));
        assert_eq!(press(letter("c"), Code::KeyC, control, false), copy);
        assert_eq!(press(letter("с"), Code::KeyC, control, false), copy);
        assert_eq!(press(letter("c"), Code::KeyC, control, true), None);
        assert_eq!(press(letter("c"), Code::KeyC, none, false), None);
        // AltGr arrives as Ctrl+Alt.
        let alt_gr = control | Modifiers::ALT;
        assert_eq!(press(letter("t"), Code::KeyT, alt_gr, false), None);
        let enter = |modifiers| press(Key::Named(Named::Enter), Code::Enter, modifiers, false);
        assert_eq!(enter(none), Some(Press::Run(Command::Open)));
        assert_eq!(enter(control), Some(Press::Run(Command::Reveal)));
        assert_eq!(
            enter(control | Modifiers::SHIFT),
            Some(Press::Run(Command::RunAsAdministrator))
        );
    }
}
