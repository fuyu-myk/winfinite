use crate::theme::{Theme, ThemeError};
use std::path::{Path, PathBuf};
use std::{fs, io};

const BUILTIN: [(&str, &str); 5] = [
    ("midnight", include_str!("../themes/midnight.toml")),
    ("daylight", include_str!("../themes/daylight.toml")),
    ("slate", include_str!("../themes/slate.toml")),
    ("paper", include_str!("../themes/paper.toml")),
    ("terminal", include_str!("../themes/terminal.toml")),
];
const EXTENSION: &str = "toml";
const MAX_ID_CHARS: usize = 40;

pub(crate) fn builtin(id: &str) -> Option<&'static str> {
    BUILTIN
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, source)| *source)
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("the theme file can't be read or written: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Theme(#[from] ThemeError),
    #[error("there is no theme called \"{0}\"")]
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeInfo {
    /// The file name without its extension.
    pub id: String,
    pub name: String,
    pub is_builtin: bool,
}

/// Built-in themes and the user's own theme files. A user's file replaces a built-in theme with
/// the same id.
#[derive(Debug, Clone)]
pub struct Library {
    folder: PathBuf,
}

impl Library {
    pub const DEFAULT: &str = "midnight";

    pub fn new(folder: impl Into<PathBuf>) -> Library {
        Library {
            folder: folder.into(),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The file that holds a user's theme, whether or not it exists.
    pub fn path(&self, id: &str) -> PathBuf {
        self.folder.join(safe_id(id)).with_extension(EXTENSION)
    }

    pub fn load(&self, id: &str) -> Result<Theme, LibraryError> {
        match fs::read_to_string(self.path(id)) {
            Ok(text) => Ok(Theme::parse(&text)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let source = builtin(id).ok_or_else(|| LibraryError::Unknown(id.to_owned()))?;
                Ok(Theme::parse(source)?)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Never fails: a broken theme is replaced with the default one, together with the reason.
    pub fn load_or_default(&self, id: &str) -> (Theme, Option<LibraryError>) {
        match self.load(id) {
            Ok(theme) => (theme, None),
            Err(error) => {
                let source = builtin(Library::DEFAULT).unwrap_or_default();
                (Theme::parse(source).unwrap_or_default(), Some(error))
            }
        }
    }

    pub fn list(&self) -> Vec<ThemeInfo> {
        let mut themes: Vec<ThemeInfo> = BUILTIN
            .iter()
            .filter_map(|(id, source)| {
                Some(ThemeInfo {
                    id: (*id).to_owned(),
                    name: Theme::parse(source).ok()?.name,
                    is_builtin: true,
                })
            })
            .collect();
        for id in self.files() {
            let name = self
                .load(&id)
                .map_or_else(|_| id.clone(), |theme| theme.name);
            themes.retain(|theme| theme.id != id);
            themes.push(ThemeInfo {
                id,
                name,
                is_builtin: false,
            });
        }
        themes
    }

    fn files(&self) -> Vec<String> {
        let mut ids: Vec<String> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == EXTENSION))
            .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
            .filter(|id| *id == safe_id(id))
            .collect();
        ids.sort();
        ids
    }

    /// Checks a theme file and copies it into the library. Returns its id.
    pub fn import(&self, file: &Path) -> Result<String, LibraryError> {
        let theme = Theme::parse(&fs::read_to_string(file)?)?;
        let wanted = safe_id(&file.file_stem().unwrap_or_default().to_string_lossy());
        let id = self.unused_id(&wanted);
        self.save(&id, &theme)?;
        Ok(id)
    }

    /// Writes a complete theme file that doesn't depend on a built-in one.
    pub fn export(&self, id: &str, file: &Path) -> Result<(), LibraryError> {
        Ok(fs::write(file, self.load(id)?.to_toml()?)?)
    }

    pub fn save(&self, id: &str, theme: &Theme) -> Result<(), LibraryError> {
        let text = theme.clone().checked()?.to_toml()?;
        fs::create_dir_all(&self.folder)?;
        let path = self.path(id);
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, text)?;
        Ok(fs::rename(temporary, path)?)
    }

    /// `wanted`, or the same with a number when it is taken.
    pub fn unused_id(&self, wanted: &str) -> String {
        let taken = |id: &str| builtin(id).is_some() || self.path(id).exists();
        let wanted = safe_id(wanted);
        std::iter::once(wanted.clone())
            .chain((2..).map(|number| format!("{wanted}-{number}")))
            .find(|id| !taken(id))
            .unwrap_or(wanted)
    }
}

/// A plain file name, so that ids can't point outside the library.
fn safe_id(text: &str) -> String {
    let id: String = text
        .chars()
        .take(MAX_ID_CHARS)
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .flat_map(char::to_lowercase)
        .collect();
    match id.trim_matches('-') {
        "" => "theme".to_owned(),
        // Windows reserves these names.
        id @ ("con" | "prn" | "aux" | "nul") => format!("{id}-theme"),
        id if is_port(id) => format!("{id}-theme"),
        id => id.to_owned(),
    }
}

fn is_port(id: &str) -> bool {
    id.len() == 4
        && (id.starts_with("com") || id.starts_with("lpt"))
        && id.ends_with(|c: char| c.is_ascii_digit())
}
