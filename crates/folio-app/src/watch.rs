//! Auto-import: watches a folder and reports new supported files.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use folio_core::Kind;
use iced::Subscription;
use iced::futures::channel::mpsc as async_mpsc;
use iced::futures::{SinkExt, StreamExt};
use notify::{EventKind, RecursiveMode, Watcher};

/// Wait this long after the last change before importing, so files being
/// copied or downloaded are complete.
const SETTLE: Duration = Duration::from_secs(2);

/// Emits batches of new or changed supported files under `folder`.
pub fn files(folder: PathBuf) -> Subscription<Vec<PathBuf>> {
    Subscription::run_with(folder, |folder| {
        let folder = folder.clone();
        iced::stream::channel(8, async move |mut output| {
            let (batch_tx, mut batch_rx) = async_mpsc::unbounded::<Vec<PathBuf>>();

            std::thread::spawn(move || watch(&folder, &batch_tx));

            while let Some(batch) = batch_rx.next().await {
                if output.send(batch).await.is_err() {
                    break;
                }
            }
        })
    })
}

/// Runs on a dedicated thread: owns the watcher and debounces its events.
fn watch(folder: &std::path::Path, batches: &async_mpsc::UnboundedSender<Vec<PathBuf>>) {
    let (tx, rx) = mpsc::channel();
    let mut watcher = match notify::recommended_watcher(tx) {
        Ok(watcher) => watcher,
        Err(e) => {
            tracing::warn!(error = %e, "cannot create folder watcher");
            return;
        }
    };
    if let Err(e) = watcher.watch(folder, RecursiveMode::Recursive) {
        tracing::warn!(folder = %folder.display(), error = %e, "cannot watch folder");
        return;
    }
    tracing::info!(folder = %folder.display(), "watching for new books");

    let mut pending = BTreeSet::new();
    loop {
        match rx.recv_timeout(SETTLE) {
            Ok(Ok(event)) => {
                if matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                    pending.extend(
                        event
                            .paths
                            .into_iter()
                            .filter(|p| Kind::from_path(p).is_some()),
                    );
                }
            }
            Ok(Err(e)) => tracing::warn!(error = %e, "watch error"),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !pending.is_empty() {
                    let batch: Vec<PathBuf> = std::mem::take(&mut pending)
                        .into_iter()
                        .filter(|p| p.is_file())
                        .collect();
                    if !batch.is_empty() && batches.unbounded_send(batch).is_err() {
                        return;
                    }
                }
                if batches.is_closed() {
                    return;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}
