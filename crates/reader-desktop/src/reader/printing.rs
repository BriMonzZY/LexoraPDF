use super::*;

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
    Page(usize, usize),
    Finished(Result<bool>),
}

impl Reader {
    #[cfg(not(windows))]
    pub(super) fn print_document(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) {}

    #[cfg(windows)]
    pub(super) fn print_document(&mut self, current: bool, w: &mut Window, cx: &mut Context<Self>) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use std::{thread, time::Duration};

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
        let source = self.commands.print_source(self.session);
        let view = view.progress();
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        // Keep the modal dialog and all potentially blocking driver calls on
        // one STA thread. Only the native owner window handle crosses threads.
        let thread = thread::Builder::new()
            .name("printer".into())
            .spawn(move || {
                let result = windows::print(owner, &name, view, current, source, &tx);
                let _ = tx.blocking_send(Update::Finished(result));
            });
        if thread.is_err() {
            self.printing.status = Some("无法启动打印线程".into());
            return;
        }
        self.printing.busy = true;
        self.printing.status = Some("正在准备打印…".into());
        self.printing.task = Some(cx.spawn_in(w, async move |weak, cx| {
            let status = loop {
                match rx.recv().await {
                    Some(Update::Page(i, total)) => {
                        let _ = weak.update_in(cx, |s, _, cx| {
                            s.printing.status =
                                Some(format!("正在打印  {i} / {total}    Esc 取消"));
                            cx.notify();
                        });
                    }
                    Some(Update::Finished(Ok(false))) => break None,
                    Some(Update::Finished(Ok(true))) => break Some("已发送到打印机".into()),
                    Some(Update::Finished(Err(err))) => break Some(format!("打印失败，{err}")),
                    None => break Some("打印线程已退出".into()),
                }
            };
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
