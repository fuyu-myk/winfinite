#![forbid(unsafe_code)]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    match winfinite_service::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("This program is started by Windows as a service. {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("The index service needs Windows.");
    ExitCode::FAILURE
}
