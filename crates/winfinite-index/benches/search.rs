use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use jiff::Zoned;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Duration;
use winfinite_core::{
    CancelToken, KnownFolder, ParseContext, SearchBackend, SearchRequest, Sort, parse,
};
use winfinite_index::{Catalog, JournalPosition, Snapshot, Volume, synthetic};

const QUERIES: [&str; 8] = [
    "e",
    "report",
    "annual report ext:pdf",
    "zzqx",
    "instl drvr",
    "ext:pdf",
    "kind:image size:>10mb",
    "サクラ",
];

fn request(source: &str) -> SearchRequest {
    let context = ParseContext {
        now: &Zoned::now(),
        folders: &|_: KnownFolder| None,
        fold_kana: false,
    };
    SearchRequest {
        generation: 1,
        query: parse(source, &context).query,
        sort: Sort::Relevance,
        limit: 100,
    }
}

/// `BENCH_ENTRIES` limits the run to one index size.
fn sizes() -> Vec<usize> {
    std::env::var("BENCH_ENTRIES")
        .ok()
        .and_then(|value| value.parse().ok())
        .map_or_else(|| vec![100_000, 1_000_000, 5_000_000], |size| vec![size])
}

fn search(c: &mut Criterion) {
    for count in sizes() {
        let index = synthetic::generate(count, 7);
        println!(
            "{count} entries use {:.1} MB",
            index.heap_bytes() as f64 / 1e6
        );
        let catalog = Catalog::new();
        catalog.insert(Arc::new(Volume::new("C:\\", index, true)));
        let mut group = c.benchmark_group(format!("search/{count}"));
        group
            .sample_size(10)
            .warm_up_time(Duration::from_millis(200))
            .measurement_time(Duration::from_millis(800));
        for source in QUERIES {
            let request = request(source);
            group.bench_function(BenchmarkId::from_parameter(source), |b| {
                b.iter(|| black_box(catalog.search(&request, &CancelToken::new())));
            });
        }
        group.finish();
    }
}

fn snapshot(c: &mut Criterion) {
    let index = synthetic::generate(1_000_000, 7);
    let folder = tempfile::tempdir().expect("temporary folder");
    let path = folder.path().join("bench.wfindex");
    let mut group = c.benchmark_group("snapshot/1000000");
    group
        .sample_size(10)
        .warm_up_time(Duration::from_millis(200))
        .measurement_time(Duration::from_secs(1));
    group.bench_function("save", |b| {
        b.iter(|| Snapshot::save(&index, JournalPosition::default(), true, &path));
    });
    group.bench_function("load", |b| b.iter(|| black_box(Snapshot::load(&path))));
    group.finish();
}

criterion_group!(benches, search, snapshot);
criterion_main!(benches);
