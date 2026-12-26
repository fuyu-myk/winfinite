use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// A key combination that works in every program, such as `Alt+Space`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Hotkey {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub windows: bool,
    pub key: Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Space,
    Enter,
    Backquote,
    /// An uppercase ASCII letter or a digit.
    Character(char),
    /// F1 to F24.
    Function(u8),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HotkeyError {
    #[error("\"{0}\" isn't a key combination such as Alt+Space")]
    Syntax(String),
    #[error("{0} needs Ctrl, Alt or the Windows key")]
    NeedsModifier(Hotkey),
    #[error("Windows keeps {0} for itself")]
    Reserved(Hotkey),
    #[error("another program already uses {0}")]
    Taken(Hotkey),
    #[error("{0} can't be used: {1}")]
    Failed(Hotkey, String),
}

impl Default for Hotkey {
    fn default() -> Self {
        Hotkey::alt(Key::Space)
    }
}

impl Hotkey {
    const NONE: Hotkey = Hotkey {
        control: false,
        alt: false,
        shift: false,
        windows: false,
        key: Key::Space,
    };

    const fn alt(key: Key) -> Hotkey {
        Hotkey {
            alt: true,
            key,
            ..Hotkey::NONE
        }
    }

    /// Combinations to offer when the wanted one is taken.
    pub fn suggestions() -> [Hotkey; 5] {
        let control_alt_space = Hotkey {
            control: true,
            ..Hotkey::alt(Key::Space)
        };
        let control_space = Hotkey {
            alt: false,
            ..control_alt_space
        };
        let alt_shift_space = Hotkey {
            shift: true,
            ..Hotkey::alt(Key::Space)
        };
        [
            Hotkey::alt(Key::Space),
            control_space,
            control_alt_space,
            alt_shift_space,
            Hotkey::alt(Key::Backquote),
        ]
    }

    /// Refuses combinations that would block typing or that Windows never hands out.
    pub fn checked(self) -> Result<Hotkey, HotkeyError> {
        let is_function = matches!(self.key, Key::Function(_));
        if !(self.control || self.alt || self.windows || is_function) {
            return Err(HotkeyError::NeedsModifier(self));
        }
        let close_window = Hotkey::alt(Key::Function(4));
        let debugger = Hotkey {
            key: Key::Function(12),
            ..Hotkey::NONE
        };
        let lock = Hotkey {
            windows: true,
            key: Key::Character('L'),
            ..Hotkey::NONE
        };
        if [close_window, debugger, lock].contains(&self) {
            return Err(HotkeyError::Reserved(self));
        }
        Ok(self)
    }
}

impl FromStr for Hotkey {
    type Err = HotkeyError;

    fn from_str(text: &str) -> Result<Hotkey, HotkeyError> {
        let error = || HotkeyError::Syntax(text.to_owned());
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop().and_then(parse_key).ok_or_else(error)?;
        let mut hotkey = Hotkey {
            key,
            ..Hotkey::NONE
        };
        for part in parts {
            let modifier = match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => &mut hotkey.control,
                "alt" => &mut hotkey.alt,
                "shift" => &mut hotkey.shift,
                "win" | "windows" => &mut hotkey.windows,
                _ => return Err(error()),
            };
            if std::mem::replace(modifier, true) {
                return Err(error());
            }
        }
        hotkey.checked()
    }
}

fn parse_key(text: &str) -> Option<Key> {
    let upper = text.to_ascii_uppercase();
    match upper.as_str() {
        "SPACE" => return Some(Key::Space),
        "ENTER" => return Some(Key::Enter),
        "`" => return Some(Key::Backquote),
        _ => {}
    }
    let mut chars = upper.chars();
    let first = chars.next().filter(char::is_ascii_alphanumeric)?;
    if chars.as_str().is_empty() {
        return Some(Key::Character(first));
    }
    let number: u8 = upper.strip_prefix('F')?.parse().ok()?;
    (1..=24).contains(&number).then_some(Key::Function(number))
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [
            (self.windows, "Win+"),
            (self.control, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if held {
                f.write_str(name)?;
            }
        }
        match self.key {
            Key::Space => f.write_str("Space"),
            Key::Enter => f.write_str("Enter"),
            Key::Backquote => f.write_str("`"),
            Key::Character(c) => write!(f, "{c}"),
            Key::Function(number) => write!(f, "F{number}"),
        }
    }
}

impl TryFrom<String> for Hotkey {
    type Error = HotkeyError;

    fn try_from(text: String) -> Result<Hotkey, HotkeyError> {
        text.parse()
    }
}

impl From<Hotkey> for String {
    fn from(hotkey: Hotkey) -> String {
        hotkey.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_round_trip() {
        for text in ["Alt+Space", "Win+Ctrl+Alt+Shift+K", "F9", "Ctrl+`", "Alt+7"] {
            assert_eq!(text.parse::<Hotkey>().unwrap().to_string(), text);
        }
        let loose: Hotkey = " control + ALT+ f24".parse().unwrap();
        assert_eq!(loose.to_string(), "Ctrl+Alt+F24");
        assert_eq!(Hotkey::default(), "Alt+Space".parse().unwrap());
        for suggestion in Hotkey::suggestions() {
            assert_eq!(suggestion.to_string().parse(), Ok(suggestion));
        }
    }

    #[test]
    fn unusable_combinations_are_refused() {
        for text in [
            "",
            "+",
            "Alt",
            "Alt+",
            "Alt+Alt+A",
            "Ctrl+F25",
            "Meta+A",
            "Alt+ä",
            "F0",
        ] {
            assert_eq!(
                text.parse::<Hotkey>(),
                Err(HotkeyError::Syntax(text.to_owned()))
            );
        }
        for text in ["A", "Shift+Space", "Enter"] {
            assert!(matches!(
                text.parse::<Hotkey>(),
                Err(HotkeyError::NeedsModifier(_))
            ));
        }
        for text in ["Alt+F4", "Win+L", "F12"] {
            assert!(matches!(
                text.parse::<Hotkey>(),
                Err(HotkeyError::Reserved(_))
            ));
        }
    }
}
