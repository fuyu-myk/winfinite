//! Follows the clipboard and drags for a test and writes down what is reported.
//! Usage: follow <log>, then one command on each line of the input.

use std::fs::File;
use std::io::{BufRead, Write, stdin};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;
use winfinite_platform::clipboard::{ClipboardWatch, Copied};
use winfinite_platform::drag::DragWatch;
use winfinite_platform::seal::{seal, unseal};

#[derive(Clone)]
struct Log(Arc<Mutex<(File, Option<Copied>)>>);

impl Log {
    fn write(&self, line: &str, copied: Option<Copied>) {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.1 = copied.or(inner.1.take());
        writeln!(inner.0, "{line}").expect("the log can be written");
    }

    fn last(&self) -> Option<Copied> {
        let inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.1.clone()
    }

    fn follow(&self) -> ClipboardWatch {
        let log = self.clone();
        let report = move |copied| log.write(&describe(&copied), Some(copied));
        ClipboardWatch::start(report).expect("the clipboard can be followed")
    }
}

fn describe(copied: &Copied) -> String {
    match copied {
        Copied::Text(text) => {
            let start: String = text.chars().take(60).collect();
            format!("text {} {start:?}", text.len())
        }
        Copied::Files(files) => {
            let names = files.iter().map(|file| file.display().to_string());
            format!("files {}", names.collect::<Vec<_>>().join("|"))
        }
        Copied::Picture(picture) => {
            let small = &picture.preview;
            let last = &small.pixels[small.pixels.len() - 4..];
            format!(
                "picture {}x{} preview {}x{} from {:?} to {last:?}",
                picture.width,
                picture.height,
                small.width,
                small.height,
                &small.pixels[..4],
            )
        }
    }
}

fn measure_seal() -> String {
    let data = vec![7; 32 << 20];
    let started = Instant::now();
    let sealed = seal(&data);
    let middle = started.elapsed();
    let is_same = sealed.and_then(|sealed| unseal(&sealed)).ok() == Some(data);
    let both = started.elapsed();
    format!("sealed 32 MB in {middle:?}, both ways in {both:?}, the same: {is_same}")
}

fn main() {
    let path = std::env::args().nth(1).expect("the log is named");
    let file = File::create(path).expect("the log can be created");
    let log = Log(Arc::new(Mutex::new((file, None))));
    let mut watch = Some(log.follow());
    let drags = log.clone();
    let report = move |is_dragging| drags.write(&format!("drag {is_dragging}"), None);
    let _drags = DragWatch::start(report).expect("drags can be followed");
    log.write("ready", None);
    for line in stdin().lock().lines() {
        let line = line.expect("commands are text");
        let (command, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let content = match command {
            "text" => Some(Copied::Text(rest.to_owned())),
            "files" => Some(Copied::Files(rest.split('|').map(PathBuf::from).collect())),
            "last" => log.last(),
            _ => None,
        };
        if let (Some(watch), Some(content)) = (&watch, content) {
            watch.put(content);
        }
        match command {
            "off" => watch = None,
            "on" => watch = Some(log.follow()),
            "seal" => log.write(&measure_seal(), None),
            _ => {}
        }
        log.write(&format!("did {line}"), None);
    }
}
