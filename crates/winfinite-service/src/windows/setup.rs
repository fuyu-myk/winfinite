//! Installs, configures and removes the service. Needs administrator rights.
#![allow(unsafe_code)]

use crate::{CONFIG_FILE, ConfigError, ServiceConfig};
use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, io, thread};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    GetNamedSecurityInfoW, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, IsWellKnownSid,
    OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES, WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows::Win32::Storage::FileSystem::CreateDirectoryW;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Services::{
    ChangeServiceConfig2W, SC_HANDLE, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
    SERVICE_REQUIRED_PRIVILEGES_INFOW, SetServiceObjectSecurity,
};
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramData, FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::{BOOL, GUID, HSTRING, PWSTR, w};
use windows_service::service::{
    Service, ServiceAccess, ServiceErrorControl, ServiceInfo, ServiceSidType, ServiceStartType,
    ServiceState, ServiceType,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use winfinite_core::DISPLAY_NAME;
use winfinite_ipc::security::SecurityDescriptor;
use winfinite_ipc::{SERVICE_NAME, SERVICE_SID};

const DESCRIPTION: &str = "Finds files by name for WinFinite. Starts when you search and stops \
                           when you are done.";

/// Administrators and the system have full control. People at this computer may start the service
/// and see whether it is running, and nothing else.
const SERVICE_ACCESS: &str = "D:(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;SY)\
                              (A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;LCRP;;;IU)";

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
const ERROR_SERVICE_MARKED_FOR_DELETE: i32 = 1072;
const STOP_TIMEOUT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(50);

#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error(transparent)]
    Service(#[from] windows_service::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("the service program has to be inside {}", .0.display())]
    UnsafeLocation(PathBuf),
    #[error("{} already exists and isn't owned by an administrator. Remove it and try again", .0.display())]
    UntrustedFolder(PathBuf),
    #[error("the service didn't stop in time")]
    StillRunning,
}

impl From<windows::core::Error> for SetupError {
    fn from(error: windows::core::Error) -> Self {
        SetupError::Io(error.into())
    }
}

/// Where the service keeps its index, settings and log.
pub fn data_folder() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_ProgramData)?.join(DISPLAY_NAME))
}

/// Registers `program` as an on-demand service, or updates an existing registration.
pub fn install(program: &Path) -> Result<(), SetupError> {
    let program = trusted_program(program)?;
    let folder = data_folder()?;
    prepare_folder(&folder)?;
    let config = ServiceConfig::load(&folder.join(CONFIG_FILE)).unwrap_or_default();
    let info = service_info(program, &config);
    let manager = ServiceManager::local_computer(
        None::<&OsStr>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    let service = match manager.open_service(SERVICE_NAME, ServiceAccess::ALL_ACCESS) {
        Ok(service) => {
            stop(&service)?;
            service.change_config(&info)?;
            service
        }
        Err(e) if os_code(&e) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => {
            manager.create_service(&info, ServiceAccess::ALL_ACCESS)?
        }
        Err(e) => return Err(e.into()),
    };
    if let Err(error) = protect(&service) {
        // A service without its protections must not stay behind.
        service.delete()?;
        return Err(error);
    }
    Ok(())
}

/// Stops and unregisters the service and deletes its data.
pub fn uninstall() -> Result<(), SetupError> {
    let manager = ServiceManager::local_computer(None::<&OsStr>, ServiceManagerAccess::CONNECT)?;
    match manager.open_service(SERVICE_NAME, ServiceAccess::ALL_ACCESS) {
        Ok(service) => {
            stop(&service)?;
            match service.delete() {
                Err(e) if os_code(&e) != Some(ERROR_SERVICE_MARKED_FOR_DELETE) => {
                    return Err(e.into());
                }
                _ => {}
            }
        }
        Err(e) if os_code(&e) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => {}
        Err(e) => return Err(e.into()),
    }
    let folder = data_folder()?;
    if !folder.try_exists()? {
        return Ok(());
    }
    check_folder(&folder)?;
    fs::remove_dir_all(folder)?;
    Ok(())
}

/// Saves new settings and restarts the service if it was running.
pub fn configure(config: &ServiceConfig) -> Result<(), SetupError> {
    let folder = data_folder()?;
    check_folder(&folder)?;
    config.save(&folder.join(CONFIG_FILE))?;
    let manager = ServiceManager::local_computer(None::<&OsStr>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(SERVICE_NAME, ServiceAccess::ALL_ACCESS)?;
    let program = service.query_config()?.executable_path;
    let program = PathBuf::from(program.to_string_lossy().trim_matches('"'));
    service.change_config(&service_info(trusted_program(&program)?, config))?;
    let was_running = stop(&service)?;
    if was_running || config.always_on {
        service.start::<&OsStr>(&[])?;
    }
    Ok(())
}

/// The saved settings. Only administrators can read them.
pub fn settings() -> Result<ServiceConfig, SetupError> {
    Ok(ServiceConfig::load(&data_folder()?.join(CONFIG_FILE))?)
}

fn service_info(program: PathBuf, config: &ServiceConfig) -> ServiceInfo {
    ServiceInfo {
        name: SERVICE_NAME.into(),
        display_name: format!("{DISPLAY_NAME} Index").into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: if config.always_on {
            ServiceStartType::AutoStart
        } else {
            ServiceStartType::OnDemand
        },
        error_control: ServiceErrorControl::Normal,
        executable_path: program,
        launch_arguments: Vec::new(),
        dependencies: Vec::new(),
        account_name: None,
        account_password: None,
    }
}

/// The service runs with high privileges, so nobody else may be able to replace its program.
fn trusted_program(program: &Path) -> Result<PathBuf, SetupError> {
    let programs = known_folder(&FOLDERID_ProgramFiles)?;
    let actual = program.canonicalize()?;
    let relative = actual
        .strip_prefix(programs.canonicalize()?)
        .map_err(|_| SetupError::UnsafeLocation(programs.clone()))?;
    Ok(programs.join(relative))
}

fn protect(service: &Service) -> Result<(), SetupError> {
    service.set_description(DESCRIPTION)?;
    // The service can then write only where its own identity is explicitly allowed to.
    service.set_config_service_sid_info(ServiceSidType::Restricted)?;
    let handle = SC_HANDLE(service.raw_handle().cast());
    let privileges = SERVICE_REQUIRED_PRIVILEGES_INFOW {
        pmszRequiredPrivileges: PWSTR(
            w!("SeChangeNotifyPrivilege\0SeImpersonatePrivilege\0")
                .as_ptr()
                .cast_mut(),
        ),
    };
    let access = SecurityDescriptor::parse(SERVICE_ACCESS)?;
    // SAFETY: the handle is open with full access. The privilege list ends with two null
    // characters and is only read, and `access` outlives the call.
    unsafe {
        ChangeServiceConfig2W(
            handle,
            SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
            Some((&raw const privileges).cast::<c_void>()),
        )?;
        SetServiceObjectSecurity(handle, DACL_SECURITY_INFORMATION, access.as_raw())?;
    }
    Ok(())
}

/// Returns whether the service was running.
fn stop(service: &Service) -> Result<bool, SetupError> {
    let deadline = Instant::now() + STOP_TIMEOUT;
    let mut was_running = false;
    loop {
        match service.query_status()?.current_state {
            ServiceState::Stopped => return Ok(was_running),
            ServiceState::Running if !was_running => {
                was_running = true;
                service.stop()?;
            }
            _ => {}
        }
        if Instant::now() >= deadline {
            return Err(SetupError::StillRunning);
        }
        thread::sleep(POLL);
    }
}

/// Creates the data folder so that only administrators and the service can open it.
fn prepare_folder(folder: &Path) -> Result<(), SetupError> {
    let access = SecurityDescriptor::parse(&format!(
        "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{SERVICE_SID})"
    ))?;
    let path = HSTRING::from(folder);
    if folder.try_exists()? {
        check_folder(folder)?;
        return apply_access(&path, &access);
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: access.as_raw().0,
        bInheritHandle: false.into(),
    };
    // SAFETY: the path and the security descriptor are valid for the duration of the call.
    unsafe { CreateDirectoryW(&path, Some(&raw const attributes)) }?;
    Ok(())
}

fn apply_access(path: &HSTRING, access: &SecurityDescriptor) -> Result<(), SetupError> {
    let mut present = BOOL::default();
    let mut defaulted = BOOL::default();
    let mut list: *mut ACL = std::ptr::null_mut();
    // SAFETY: the outputs are writable. `list` points into `access`, which outlives both calls.
    unsafe {
        GetSecurityDescriptorDacl(
            access.as_raw(),
            &raw mut present,
            &raw mut list,
            &raw mut defaulted,
        )?;
        SetNamedSecurityInfoW(
            path,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(list),
            None,
        )
        .ok()?;
    }
    Ok(())
}

/// Any user can create folders in `ProgramData`, so one that is already there may be a trap.
pub(super) fn check_folder(folder: &Path) -> Result<(), SetupError> {
    let untrusted = || SetupError::UntrustedFolder(folder.to_owned());
    let found = fs::symlink_metadata(folder)?;
    if !found.is_dir() || found.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(untrusted());
    }
    let mut owner = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the path is null-terminated and the outputs are writable.
    unsafe {
        GetNamedSecurityInfoW(
            &HSTRING::from(folder),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            None,
            None,
            &raw mut descriptor,
        )
    }
    .ok()?;
    let trusted = [WinBuiltinAdministratorsSid, WinLocalSystemSid]
        .into_iter()
        // SAFETY: `owner` points into `descriptor`, which is freed below.
        .any(|sid| unsafe { IsWellKnownSid(owner, sid) }.as_bool());
    // SAFETY: allocated by GetNamedSecurityInfoW and freed once.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    if trusted { Ok(()) } else { Err(untrusted()) }
}

/// Asks Windows instead of the environment, which the caller could have changed.
fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    // SAFETY: `id` is valid. The returned string is copied and then freed once.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let folder = PathBuf::from(OsString::from_wide(path.as_wide()));
        CoTaskMemFree(Some(path.0.cast()));
        Ok(folder)
    }
}

fn os_code(error: &windows_service::Error) -> Option<i32> {
    match error {
        windows_service::Error::Winapi(e) => e.raw_os_error(),
        _ => None,
    }
}
