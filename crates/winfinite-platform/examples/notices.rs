//! Reads notifications for the system test. It writes what it sees to the file that is its first
//! argument. The others can be something to do.

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    if let [file, rest @ ..] = words.as_slice() {
        run(file.into(), rest);
    }
}

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;
use winfinite_platform::notifications::{Access, Notice, Notifications};
use winfinite_platform::shell::{Action, perform};

fn run(file: PathBuf, rest: &[&str]) {
    let (sender, reports) = channel();
    let notifications = Notifications::start(move |access, notices| {
        write(&file, access, &notices);
        sender.send(()).ok();
    })
    .unwrap();
    reports.recv().unwrap();
    match rest {
        ["remove", id] => notifications.remove(id.parse().unwrap()),
        ["clear"] => notifications.clear(),
        ["ask"] => notifications.ask(),
        ["open", app_id] => perform(&Action::LaunchApp((*app_id).to_owned())).unwrap(),
        _ => loop {
            thread::park();
        },
    }
    thread::sleep(Duration::from_secs(2));
}

fn write(file: &Path, access: Access, notices: &[Notice]) {
    let mut text = format!("{access:?}\n");
    for notice in notices {
        let Notice {
            id,
            app,
            app_id,
            title,
            text: rest,
            arrived,
        } = notice;
        let age = arrived.elapsed().unwrap_or_default().as_secs();
        text += &format!("{id}\t{app}\t{app_id}\t{title}\t{rest}\t{age}\n");
    }
    let draft = file.with_extension("draft");
    fs::write(&draft, text).unwrap();
    fs::rename(draft, file).unwrap();
}
