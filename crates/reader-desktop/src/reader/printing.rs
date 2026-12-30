use super::*;

#[cfg(windows)]
use tokio::sync::watch;

#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod windows;

#[derive(Default)]
pub(super) struct State {
    pub allowed: bool,
    pub busy: bool,
    pub status: Option<String>,
    task: Option<Task<()>>,
}

impl State {
    pub fn available(&self) -> bool {
        cfg!(windows) && self.allowed && !self.busy
    }

    pub fn cancel(&mut self) {
        // Dropping the receiver also cancels outstanding work on a file switch.
        self.task = None;
        self.busy = false;
        self.status = None;
    }
}

#[cfg(windows)]
enum Update {
    Preparing,
    Page(usize, usize),
    Finished(Result<bool>),
}

#[cfg(windows)]
struct Job {
    source: reader_app::PrintSource,
    view: reader_core::ReadingProgress,
    current: bool,
    updates: watch::Sender<Update>,
}

// Both Windows print dialogs use one-based, inclusive page numbers.
#[cfg(windows)]
fn page_range(first: usize, last: usize, count: usize) -> Option<std::ops::Range<usize>> {
    (first > 0 && first <= last && last <= count).then(|| first - 1..last)
}

#[cfg(windows)]
impl Job {
    fn start(self: Arc<Self>, owner: isize, name: String) -> Result<Option<preview::Registration>> {
        // Register on the window thread. Keep the older GDI path for systems
        // without WinRT desktop printing, before any print job is submitted.
        match preview::show(owner, &name, self.clone()) {
            Ok(registration) => Ok(Some(registration)),
            Err(err) => {
                eprintln!("PrintManager unavailable: {err}");
                std::thread::Builder::new()
                    .name("printer".into())
                    .spawn(move || {
                        let result = windows::print(owner, &name, &self);
                        let _ = self.updates.send(Update::Finished(result));
                    })
                    .map_err(|_| anyhow::anyhow!("无法启动打印线程"))?;
                Ok(None)
            }
        }
    }
}

impl Reader {
    #[cfg(not(windows))]
    pub(super) fn print_document(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) {}

    #[cfg(windows)]
    pub(super) fn print_document(&mut self, current: bool, w: &mut Window, cx: &mut Context<Self>) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use std::time::Duration;

        let Some(view) = &self.view else { return };
        if !self.printing.available() {
            return;
        }
        let Ok(RawWindowHandle::Win32(handle)) =
            HasWindowHandle::window_handle(&*w).map(|h| h.as_raw())
        else {
            self.printing.status = Some("无法打开打印窗口".into());
            return;
        };
        let owner = handle.hwnd.get();
        let name = self.document_name().unwrap_or_else(|| APP_NAME.to_owned());
        // WinRT calls from multiple threads. Only the latest progress matters.
        let (updates, mut rx) = watch::channel(Update::Preparing);
        let job = Arc::new(Job {
            source: self.commands.print_source(self.session),
            view: view.progress(),
            current,
            updates,
        });
        self.printing.busy = true;
        self.printing.status = Some("正在准备打印…".into());
        self.printing.task = Some(cx.spawn_in(w, async move |weak, cx| {
            let status = match job.start(owner, name) {
                Err(err) => Some(err.to_string()),
                Ok(_registration) => loop {
                    if rx.changed().await.is_err() {
                        break Some("打印线程已退出".into());
                    }
                    let progress = match &*rx.borrow_and_update() {
                        Update::Preparing => continue,
                        Update::Page(i, total) => format!("正在打印  {i} / {total}    Esc 取消"),
                        Update::Finished(Ok(false)) => break None,
                        Update::Finished(Ok(true)) => break Some("已发送到打印机".into()),
                        Update::Finished(Err(err)) => break Some(format!("打印失败，{err}")),
                    };
                    if weak
                        .update_in(cx, |s, _, cx| {
                            s.printing.status = Some(progress);
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                },
            };
            drop(rx);
            #[cfg(feature = "ui-test")]
            eprintln!("print_result={}", status.as_deref().unwrap_or("cancelled"));
            let _ = weak.update_in(cx, |s, _, cx| {
                s.printing.busy = false;
                s.printing.status = status;
                cx.notify();
            });
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = weak.update_in(cx, |s, _, cx| {
                s.printing.status = None;
                cx.notify();
            });
        }));
    }
}
