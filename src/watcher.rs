use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{unbounded, Sender};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::RwLock;

use crate::index::FileIndex;

pub enum WatcherMsg {
    Changed,
}

pub fn start_filesystem_watcher(
    drives: Vec<String>,
    index: Arc<RwLock<FileIndex>>,
    notify_ui: Sender<WatcherMsg>,
) {
    std::thread::Builder::new()
        .name("ee-fs-watcher".into())
        .spawn(move || {
            let (tx, rx) = unbounded::<notify::Result<Event>>();
            let Ok(mut watcher) = RecommendedWatcher::new(
                move |res| {
                    let _ = tx.send(res);
                },
                notify::Config::default(),
            ) else {
                return;
            };

            for drive in &drives {
                let _ = watcher.watch(&PathBuf::from(drive), RecursiveMode::Recursive);
            }

            let mut pending_upserts: Vec<PathBuf> = Vec::new();
            let mut pending_removes: Vec<PathBuf> = Vec::new();

            loop {
                let first = match rx.recv() {
                    Ok(ev) => ev,
                    Err(_) => break,
                };
                collect_event(first, &mut pending_upserts, &mut pending_removes);

                // Coalesce bursts for 120ms so builds/installs don't thrash the index lock
                let deadline = std::time::Instant::now() + Duration::from_millis(120);
                while let Ok(ev) = rx.recv_deadline(deadline) {
                    collect_event(ev, &mut pending_upserts, &mut pending_removes);
                }

                if pending_upserts.is_empty() && pending_removes.is_empty() {
                    continue;
                }

                {
                    let mut idx = index.write();
                    for p in pending_removes.drain(..) {
                        idx.remove_path(&p);
                    }
                    for p in pending_upserts.drain(..) {
                        idx.upsert_path(&p);
                    }
                }

                let _ = notify_ui.send(WatcherMsg::Changed);
            }
        })
        .ok();
}

fn collect_event(
    res: notify::Result<Event>,
    upserts: &mut Vec<PathBuf>,
    removes: &mut Vec<PathBuf>,
) {
    let Ok(ev) = res else {
        return;
    };
    // Skip our own cache/settings writes to avoid feedback loops
    let is_self_data = ev.paths.iter().any(|p| {
        p.to_string_lossy()
            .contains("NE Tech\\Everything Else\\index.bin")
    });
    if is_self_data {
        return;
    }

    match ev.kind {
        EventKind::Remove(_) => {
            removes.extend(ev.paths);
        }
        EventKind::Create(_) | EventKind::Modify(_) => {
            for p in ev.paths {
                if p.exists() {
                    upserts.push(p);
                } else {
                    removes.push(p);
                }
            }
        }
        _ => {}
    }
}
