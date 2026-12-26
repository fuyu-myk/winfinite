use anyhow::Result;
use jiff::Zoned;
use std::time::{Duration, Instant};
use winfinite_core::{
    CancelToken, KnownFolder, ParseContext, SearchBackend, SearchRequest, Sort, parse,
};
use winfinite_index::{Catalog, Volume, synthetic};

const QUERIES: [&str; 7] = [
    "e",
    "report",
    "annual report ext:pdf",
    "instl drvr",
    "kind:image size:>10mb",
    "modified:week",
    "サクラ",
];
const ROUNDS: usize = 20;

#[derive(clap::Args)]
pub struct Args {
    /// How many files to make up
    #[arg(long, default_value_t = 1_000_000)]
    files: usize,
}

pub fn run(args: &Args) -> Result<()> {
    let index = synthetic::generate(args.files, 1);
    println!(
        "{} files, {:.1} MB in memory",
        index.len(),
        index.heap_bytes() as f64 / 1e6
    );
    let catalog = Catalog::new();
    catalog.insert(Volume::new(r"C:\", index, true).into());
    println!("{:>9} {:>9}  query", "median", "p95");
    for text in QUERIES {
        let mut times = (0..ROUNDS)
            .map(|_| time(&catalog, text))
            .collect::<Result<Vec<_>>>()?;
        times.sort_unstable();
        let at = |percent: usize| times[(ROUNDS * percent / 100).min(ROUNDS - 1)];
        println!("{} {}  {text}", millis(at(50)), millis(at(95)));
    }
    Ok(())
}

fn time(catalog: &Catalog, text: &str) -> Result<Duration> {
    let context = ParseContext {
        now: &Zoned::now(),
        folders: &|_: KnownFolder| None,
        fold_kana: false,
    };
    let request = SearchRequest {
        generation: 1,
        query: parse(text, &context).query,
        sort: Sort::Relevance,
        limit: 50,
    };
    let started = Instant::now();
    catalog.search(&request, &CancelToken::new())?;
    Ok(started.elapsed())
}

fn millis(time: Duration) -> String {
    format!("{:6.2} ms", time.as_secs_f64() * 1000.0)
}
