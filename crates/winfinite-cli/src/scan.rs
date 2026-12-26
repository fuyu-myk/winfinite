use anyhow::Result;
use std::path::PathBuf;
use std::time::Instant;
use winfinite_core::CancelToken;
use winfinite_index::{Index, walk};

#[derive(clap::Args)]
pub struct Args {
    /// A drive such as C:\ or any folder
    path: PathBuf,
    /// List every folder even if the drive has a change journal
    #[arg(long)]
    walk: bool,
}

pub fn run(args: &Args) -> Result<()> {
    let started = Instant::now();
    let index = match volume_index(args)? {
        Some(index) => index,
        None => walk::walk(&args.path, &CancelToken::new(), |_| {})?,
    };
    println!(
        "{} files and folders in {:.1} s, {:.1} MB in memory",
        index.len(),
        started.elapsed().as_secs_f64(),
        index.heap_bytes() as f64 / 1e6
    );
    Ok(())
}

/// Reads the file table when the path is a whole NTFS drive.
#[cfg(windows)]
fn volume_index(args: &Args) -> Result<Option<Index>> {
    use anyhow::Context;
    use winfinite_ntfs::tracker::Tracker;
    use winfinite_ntfs::volume::{Volume, drives};

    let wanted = args.path.to_string_lossy();
    let drive = drives().into_iter().find(|drive| {
        drive
            .root
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(wanted.trim_end_matches('\\'))
            && drive.file_system.as_deref() == Some("NTFS")
    });
    let Some(drive) = drive.filter(|_| !args.walk) else {
        return Ok(None);
    };
    let volume = Volume::open(&drive.root)
        .context("reading a whole drive needs administrator rights, or use --walk")?;
    let (index, _) = Tracker::scan(volume, &CancelToken::new(), |_| {})?;
    Ok(Some(index))
}

#[cfg(not(windows))]
#[expect(clippy::unnecessary_wraps, reason = "matches the Windows version")]
fn volume_index(_: &Args) -> Result<Option<Index>> {
    Ok(None)
}
