//! Opens files through the Windows shell. Paths are always passed as data, never as commands.

use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Open(PathBuf),
    /// Shows the item in File Explorer.
    Reveal(PathBuf),
    /// Opens a terminal in a folder.
    Terminal(PathBuf),
    RunAsAdministrator(PathBuf),
    /// Starts an installed app by its id.
    LaunchApp(String),
}

#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    /// The person said no when Windows asked.
    #[error("you didn't allow it")]
    Declined,
    #[error(transparent)]
    Failed(#[from] io::Error),
}

/// Can take a while, so call it on a background thread.
pub fn perform(action: &Action) -> Result<(), ShellError> {
    system::perform(action)
}

/// Whether "run as administrator" makes sense for a file.
pub fn can_run_as_administrator(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["exe", "msi", "bat", "cmd", "com"]
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
    })
}

/// Runs a WinFinite program with administrator rights after Windows has asked for consent.
/// `arguments` must not contain anything that needs quoting.
pub fn run_elevated(program: &Path, arguments: &[String]) -> Result<(), ShellError> {
    let is_plain = |argument: &String| {
        !argument.is_empty()
            && argument
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-:,".contains(&byte))
    };
    if !arguments.iter().all(is_plain) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
    }
    system::run_elevated(program, &arguments.join(" "))
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{Action, Path, ShellError, io};
    use crate::com::{Com, ItemId};
    use std::ffi::OsStr;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::time::Duration;
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0, WIN32_ERROR};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{
        SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
        SHELLEXECUTEINFOW, SHOpenFolderAndSelectItems, ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};
    use windows::core::{HSTRING, PCWSTR, w};

    const CREATE_NEW_CONSOLE: u32 = 0x10;
    const ELEVATED_TIMEOUT: Duration = Duration::from_secs(120);

    impl From<windows::core::Error> for ShellError {
        fn from(error: windows::core::Error) -> ShellError {
            match WIN32_ERROR::from_error(&error) {
                Some(ERROR_CANCELLED) => ShellError::Declined,
                _ => ShellError::Failed(error.into()),
            }
        }
    }

    pub fn perform(action: &Action) -> Result<(), ShellError> {
        let _com = Com::start()?;
        match action {
            Action::Open(path) => open(&ItemId::of_path(path)?, path.parent()),
            Action::LaunchApp(id) => {
                let name = HSTRING::from(format!(r"shell:AppsFolder\{id}"));
                open(&ItemId::parse(&name)?, None)
            }
            Action::Reveal(path) => {
                let item = ItemId::of_path(path)?;
                // SAFETY: `item` is a valid absolute item. Without children it is selected itself.
                Ok(unsafe { SHOpenFolderAndSelectItems(item.as_ptr(), None, 0) }?)
            }
            Action::Terminal(folder) => Ok(terminal(folder)?),
            Action::RunAsAdministrator(path) => run_as_administrator(path),
        }
    }

    fn open(item: &ItemId, folder: Option<&Path>) -> Result<(), ShellError> {
        let folder = folder.map(HSTRING::from).unwrap_or_default();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_IDLIST | SEE_MASK_NOASYNC,
            lpIDList: item.as_ptr().cast(),
            lpDirectory: PCWSTR(folder.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: everything `info` points to outlives the call.
        Ok(unsafe { ShellExecuteExW(&raw mut info) }?)
    }

    fn run_as_administrator(path: &Path) -> Result<(), ShellError> {
        if !super::can_run_as_administrator(path) || !path.is_absolute() {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        let file = HSTRING::from(path);
        let folder = path.parent().map(HSTRING::from).unwrap_or_default();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpDirectory: PCWSTR(folder.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: everything `info` points to outlives the call.
        Ok(unsafe { ShellExecuteExW(&raw mut info) }?)
    }

    pub fn run_elevated(program: &Path, arguments: &str) -> Result<(), ShellError> {
        let _com = Com::start()?;
        let file = HSTRING::from(program);
        let arguments = HSTRING::from(arguments);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(arguments.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        let mut code = 1;
        // SAFETY: everything `info` points to outlives the call. The process handle belongs to
        // this function and is closed once.
        unsafe {
            ShellExecuteExW(&raw mut info)?;
            let millis = ELEVATED_TIMEOUT.as_millis() as u32;
            let finished = WaitForSingleObject(info.hProcess, millis) == WAIT_OBJECT_0;
            let result = GetExitCodeProcess(info.hProcess, &raw mut code);
            CloseHandle(info.hProcess)?;
            result?;
            if !finished {
                return Err(io::Error::from(io::ErrorKind::TimedOut).into());
            }
        }
        match code {
            0 => Ok(()),
            code => {
                let failed = io::Error::other(format!("the change failed with code {code}"));
                Err(failed.into())
            }
        }
    }

    /// The folder is only ever the new process's working directory, not part of its command line.
    fn terminal(folder: &Path) -> io::Result<()> {
        let start = |program: &OsStr, arguments: &[&str]| {
            Command::new(program)
                .args(arguments)
                .current_dir(folder)
                .creation_flags(CREATE_NEW_CONSOLE)
                .spawn()
                .map(drop)
        };
        match start(OsStr::new("wt.exe"), &["-d", "."]) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && folder.is_dir() => {
                start(OsStr::new("powershell.exe"), &["-NoLogo"])
            }
            other => other,
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Action, Path, ShellError, io};
    use std::process::Command;

    pub fn perform(action: &Action) -> Result<(), ShellError> {
        let mut command = Command::new("open");
        match action {
            Action::Open(path) => command.arg(path),
            Action::Reveal(path) => command.arg("-R").arg(path),
            Action::Terminal(folder) => command.args(["-a", "Terminal"]).arg(folder),
            Action::LaunchApp(id) => command.arg(id),
            Action::RunAsAdministrator(_) => return Err(unsupported()),
        };
        command.spawn()?;
        Ok(())
    }

    pub fn run_elevated(_: &Path, _: &str) -> Result<(), ShellError> {
        Err(unsupported())
    }

    fn unsupported() -> ShellError {
        io::Error::from(io::ErrorKind::Unsupported).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_programs_run_as_administrator() {
        assert!(can_run_as_administrator(Path::new(r"setup.EXE")));
        for path in ["notes.txt", "exe", "folder"] {
            assert!(!can_run_as_administrator(Path::new(path)));
        }
    }

    #[test]
    fn elevated_arguments_cannot_smuggle_anything() {
        for argument in ["", "a b", "\"", "&calc", "a\\b", "%PATH%"] {
            let result = run_elevated(Path::new("missing"), &[argument.to_owned()]);
            assert!(matches!(
                result,
                Err(ShellError::Failed(e)) if e.kind() == io::ErrorKind::InvalidInput
            ));
        }
    }
}
