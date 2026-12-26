use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use jiff::{Timestamp, Zoned};
use std::io::{self, Write};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};
use winfinite_core::{
    BackendError, BackendStatus, CancelToken, ParseContext, Parsed, SearchBackend, SearchRequest,
    SearchResponse, Sort, parse,
};
use winfinite_index::{Catalog, Volume, walk};
use winfinite_platform::folders::known_folder;

const RETRY: Duration = Duration::from_millis(20);

#[derive(clap::Args)]
pub struct Args {
    /// What to search for, such as: report ext:pdf modified:month
    #[arg(required = true)]
    text: Vec<String>,
    /// Show at most this many results
    #[arg(short = 'n', long, default_value_t = 20)]
    limit: usize,
    #[arg(short, long, value_enum, default_value_t = Order::Relevance)]
    sort: Order,
    /// Show sizes and dates
    #[arg(short, long)]
    long: bool,
    /// Search with a running copy of Everything
    #[arg(long, conflicts_with = "folder")]
    everything: bool,
    /// List this folder and search it, without the index service
    #[arg(long)]
    folder: Option<PathBuf>,
    /// Seconds to wait for the index to be ready
    #[arg(long, default_value_t = 10)]
    wait: u64,
    /// Show how long the search took
    #[arg(long)]
    time: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Order {
    Relevance,
    Name,
    Size,
    Modified,
}

impl From<Order> for Sort {
    fn from(order: Order) -> Sort {
        match order {
            Order::Relevance => Sort::Relevance,
            Order::Name => Sort::Name,
            Order::Size => Sort::Size,
            Order::Modified => Sort::Modified,
        }
    }
}

pub fn run(args: &Args) -> Result<()> {
    let text = args.text.join(" ");
    let Parsed { query, hints } = parse(
        &text,
        &ParseContext {
            now: &Zoned::now(),
            folders: &known_folder,
            fold_kana: false,
        },
    );
    for hint in hints {
        eprintln!("note: {}", hint.kind);
    }
    let request = SearchRequest {
        generation: 1,
        query,
        sort: args.sort.into(),
        limit: args.limit,
    };
    let backend = backend(args)?;
    let started = Instant::now();
    let response = search(backend.as_ref(), &request, Duration::from_secs(args.wait))?;
    let took = started.elapsed();
    print(&response, args.long)?;
    if response.truncated {
        eprintln!("There are more results. Use --limit to see them.");
    }
    if response.partial_metadata {
        eprintln!("Sizes and dates are still being read, so results may be missing.");
    }
    if args.time {
        eprintln!("{:.1} ms", took.as_secs_f64() * 1000.0);
    }
    Ok(())
}

fn backend(args: &Args) -> Result<Box<dyn SearchBackend>> {
    if let Some(folder) = &args.folder {
        let root = std::path::absolute(folder)?;
        let index = walk::walk(&root, &CancelToken::new(), |_| {})?;
        let root = root.to_str().context("the folder name isn't valid text")?;
        let catalog = Catalog::new();
        catalog.insert(Volume::new(root, index, true).into());
        catalog.set_status(BackendStatus::Ready);
        return Ok(Box::new(catalog));
    }
    system_backend(args.everything)
}

#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "other systems have no backend")]
fn system_backend(everything: bool) -> Result<Box<dyn SearchBackend>> {
    Ok(if everything {
        Box::new(winfinite_everything::EverythingBackend::new())
    } else {
        Box::new(winfinite_ipc::ServiceBackend::new())
    })
}

#[cfg(not(windows))]
fn system_backend(_: bool) -> Result<Box<dyn SearchBackend>> {
    bail!("only --folder works on this system")
}

/// Waits until every drive can be searched, then searches once.
fn search(
    backend: &dyn SearchBackend,
    request: &SearchRequest,
    patience: Duration,
) -> Result<SearchResponse> {
    let deadline = Instant::now() + patience;
    loop {
        match backend.status() {
            BackendStatus::Ready => match backend.search(request, &CancelToken::new()) {
                // The service can stop in between.
                Err(BackendError::NotReady(_)) => {}
                other => return Ok(other?),
            },
            BackendStatus::Unavailable { reason } => bail!(reason),
            status if Instant::now() >= deadline => {
                bail!("the index isn't ready yet ({})", describe(&status))
            }
            _ => {}
        }
        thread::sleep(RETRY);
    }
}

pub fn describe(status: &BackendStatus) -> String {
    match status {
        BackendStatus::Ready => "ready".to_owned(),
        BackendStatus::Starting => "starting".to_owned(),
        BackendStatus::CatchingUp => "catching up with recent changes".to_owned(),
        BackendStatus::Indexing { files_seen } => format!("indexing, {files_seen} files so far"),
        BackendStatus::Unavailable { reason } => reason.clone(),
    }
}

fn print(response: &SearchResponse, long: bool) -> io::Result<()> {
    let mut out = io::stdout().lock();
    for hit in &response.hits {
        if long {
            let size = hit.size.map(|size| size.to_string()).unwrap_or_default();
            let modified = hit
                .modified
                .and_then(|time| Timestamp::try_from(time).ok())
                .map(|time| {
                    let local = time.to_zoned(jiff::tz::TimeZone::system());
                    local.strftime("%Y-%m-%d %H:%M").to_string()
                })
                .unwrap_or_default();
            write!(out, "{size:>14}  {modified:16}  ")?;
        }
        writeln!(out, "{}", hit.path.display())?;
    }
    Ok(())
}
