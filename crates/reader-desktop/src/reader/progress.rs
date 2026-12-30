use super::*;
use reader_app::Document;
use reader_app::history::HashFile;
use reader_core::ReadingProgress;
use std::time::Duration;

pub(super) struct Tracker {
    pub(super) id: i64,
    pending_hash: Option<HashFile>,
    last: ReadingProgress,
    pending: bool,
    pub(super) failed: bool,
}

impl Reader {
    pub(super) fn begin_reading(&mut self, doc: Document, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.file.clone() else {
            return;
        };
        let (width, height) = self.dimensions(w);
        // Allow background size measurements, but don't paint page 1 or
        // accept input there while waiting for a saved location.
        self.pending_view = Some(Layout::new(doc.count, &doc.first, width, height));
        let session = self.session;
        let identified = doc.fingerprint.is_some();
        let reply = self.history.store.record(path, doc.fingerprint, doc.count);
        cx.spawn_in(w, async move |weak, cx| {
            let result = reply.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                if session != s.session {
                    return;
                }
                let Some(mut view) = s.pending_view.take() else {
                    return;
                };
                let (width, height) = s.dimensions(w);
                view.resize(width, height);
                if let Ok(record) = result
                    && identified
                {
                    if let Some(saved) = record.progress {
                        view.restore(saved);
                        #[cfg(feature = "ui-test")]
                        trace("restored", &view);
                    }
                    s.progress = Some(Tracker {
                        id: record.id,
                        pending_hash: record.pending_hash,
                        last: view.progress(),
                        pending: false,
                        failed: false,
                    });
                } else {
                    s.problem = Some("本次无法记忆阅读进度".into());
                }
                s.view = Some(view);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn watch_progress(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(view), Some(tracker)) = (&self.view, &mut self.progress) else {
            return;
        };
        if tracker.pending || tracker.last == view.progress() {
            return;
        }
        // Sample the newest position at most twice a second, even during a
        // continuous scroll. Never queue a second periodic write behind a slow one.
        tracker.pending = true;
        let session = self.session;
        let timer = cx.background_executor().timer(Duration::from_millis(500));
        cx.spawn_in(w, async move |weak, cx| {
            timer.await;
            let Ok(Some(reply)) = weak.update_in(cx, |s, _, _| {
                if session != s.session {
                    return None;
                }
                let tracker = s.progress.as_mut()?;
                let view = s.view.as_ref()?;
                let current = view.progress();
                if tracker.last == current {
                    tracker.pending = false;
                    return None;
                }
                #[cfg(feature = "ui-test")]
                trace("checkpoint", view);
                tracker.last = current.clone();
                Some(
                    s.history
                        .store
                        .save(tracker.id, current, tracker.pending_hash.clone()),
                )
            }) else {
                return;
            };
            let failed = reply.await.is_err();
            let _ = weak.update_in(cx, |s, _, cx| {
                if session == s.session
                    && let Some(tracker) = &mut s.progress
                {
                    tracker.pending = false;
                    tracker.failed = failed;
                    if !failed {
                        tracker.pending_hash = None;
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn finish_reading(&mut self) {
        if let (Some(view), Some(tracker)) = (&self.view, self.progress.take()) {
            let current = view.progress();
            if tracker.pending || tracker.failed || tracker.last != current {
                #[cfg(feature = "ui-test")]
                trace("final_save", view);
                // Enqueue synchronously. The storage thread drains before main exits.
                drop(
                    self.history
                        .store
                        .save(tracker.id, current, tracker.pending_hash),
                );
            }
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.finish_reading();
    }
}

#[cfg(feature = "ui-test")]
fn trace(label: &str, view: &Layout) {
    let p = view.progress();
    eprintln!(
        "{label} page={} x={:.6} y={:.6} center={:.8} top={:.8} zoom={:?} angle={}",
        p.page + 1,
        view.x,
        view.y,
        p.center_x,
        p.top,
        p.zoom,
        view.rotation(p.page).degrees()
    );
}
