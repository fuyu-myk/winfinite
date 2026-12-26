use anyhow::Result;

#[cfg(windows)]
pub fn run() -> Result<()> {
    use crate::query::describe;
    use winfinite_core::{BackendStatus, SearchBackend};

    let service = winfinite_ipc::ServiceBackend::new().status();
    report(
        "Index service",
        &describe(&service),
        !matches!(service, BackendStatus::Unavailable { .. }),
    );
    for drive in winfinite_ntfs::volume::drives() {
        let system = drive.file_system.as_deref().unwrap_or("not readable");
        let by_default = drive.is_fixed && system == "NTFS";
        let note = if by_default {
            "searched"
        } else {
            "not searched unless added"
        };
        report(
            &format!("Drive {}", drive.root),
            &format!("{system}, {note}"),
            true,
        );
    }
    let everything = winfinite_everything::EverythingBackend::new().status();
    report("Everything (optional)", &describe(&everything), true);
    anyhow::ensure!(
        !matches!(service, BackendStatus::Unavailable { .. }),
        "the index service needs attention"
    );
    Ok(())
}

#[cfg(windows)]
fn report(what: &str, state: &str, good: bool) {
    println!(
        "{} {what}: {state}",
        if good { "ok     " } else { "problem" }
    );
}

#[cfg(not(windows))]
pub fn run() -> Result<()> {
    anyhow::bail!("the index service needs Windows")
}
