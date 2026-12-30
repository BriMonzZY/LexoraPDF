//! Desktop WinRT printing. Windows requests preview pages on demand and
//! supplies a separate package target when the user actually chooses Print.
mod drawing;

use super::{Job, Update, page_range};
use std::sync::{Arc, Mutex};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::Printing::{
        IPrintDocumentSource, IPrintDocumentSource_Impl, PrintManager, PrintPageDescription,
        PrintPageRange, PrintTask, PrintTaskCompletedEventArgs, PrintTaskCompletion,
        PrintTaskOptions, PrintTaskRequestedEventArgs, PrintTaskSourceRequestedHandler,
        StandardPrintTaskOptions,
    },
    Win32::{
        Foundation::{E_ABORT, E_FAIL, E_INVALIDARG, HWND},
        Graphics::Printing::{FinalPageCount, IPrintPreviewDxgiPackageTarget},
        Storage::Xps::Printing::IPrintDocumentPackageTarget,
        System::WinRT::Printing::{
            IPrintDocumentPageSource, IPrintDocumentPageSource_Impl, IPrintManagerInterop,
            IPrintPreviewPageCollection, IPrintPreviewPageCollection_Impl,
        },
    },
};
use windows_core::{
    AgileReference, Error, HSTRING, IInspectable, Interface, Ref, Result, factory, implement,
};
use windows_future::IAsyncOperation;

pub(super) struct Registration {
    manager: PrintManager,
    token: i64,
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.manager.RemovePrintTaskRequested(self.token);
    }
}

pub(super) fn show(owner: isize, name: &str, job: Arc<Job>) -> Result<Registration> {
    let interop = factory::<PrintManager, IPrintManagerInterop>()?;
    let hwnd = HWND(owner as _);
    let manager: PrintManager = unsafe { interop.GetForWindow(hwnd)? };
    let title = HSTRING::from(name);
    let updates = job.updates.clone();
    let token = manager.PrintTaskRequested(&TypedEventHandler::<
        PrintManager,
        PrintTaskRequestedEventArgs,
    >::new(move |_, args| {
        args.ok()
            .and_then(|args| job.request(&title, args))
            .inspect_err(|err| job.fail(err))
    }))?;
    let registration = Registration { manager, token };
    let operation: IAsyncOperation<bool> = unsafe { interop.ShowPrintUIForWindowAsync(hwnd)? };
    // A shown dialog completes later through PrintTask.Completed. Once the
    // request is started, don't open a second dialog on asynchronous errors.
    let notify = updates.clone();
    if let Err(err) = operation.when(move |shown| {
        if !matches!(shown, Ok(true)) {
            let _ = notify.send(Update::Finished(shown.map_err(Into::into)));
        }
    }) {
        let _ = updates.send(Update::Finished(Err(err.into())));
    }
    Ok(registration)
}

impl Job {
    fn fail(&self, err: &Error) {
        #[cfg(feature = "ui-test")]
        eprintln!("print_error={err:?}");
        let _ = self.updates.send(Update::Finished(Err(err.clone().into())));
    }

    fn request(
        self: &Arc<Self>,
        title: &HSTRING,
        args: &PrintTaskRequestedEventArgs,
    ) -> Result<()> {
        let job = self.clone();
        let task = args.Request()?.CreatePrintTask(
            title,
            &PrintTaskSourceRequestedHandler::new(move |args| {
                let source: IPrintDocumentSource = Document(job.clone()).into();
                args.ok()
                    .and_then(|args| args.SetSource(&source))
                    .inspect_err(|err| job.fail(err))
            }),
        )?;
        let updates = self.updates.clone();
        task.Completed(
            &TypedEventHandler::<PrintTask, PrintTaskCompletedEventArgs>::new(move |_, args| {
                let result = match args.ok().and_then(|args| args.Completion()) {
                    Ok(PrintTaskCompletion::Submitted) => Ok(true),
                    Ok(PrintTaskCompletion::Failed) => Err(anyhow::anyhow!("无法提交打印任务")),
                    Ok(_) => Ok(false),
                    Err(err) => Err(err.into()),
                };
                let _ = updates.send(Update::Finished(result));
                Ok(())
            }),
        )?;
        task.SetIsPreviewEnabled(true)?;
        let options = task.Options()?;
        let ranges = options.PageRangeOptions()?;
        ranges.SetAllowAllPages(true)?;
        ranges.SetAllowCurrentPage(false)?;
        ranges.SetAllowCustomSetOfPages(true)?;
        options
            .DisplayedOptions()?
            .Append(&StandardPrintTaskOptions::CustomPageRanges()?)?;
        if self.current {
            options
                .CustomPageRanges()?
                .Append(&PrintPageRange::CreateWithSinglePage(
                    self.view.page as i32 + 1,
                )?)?;
        }
        Ok(())
    }

    fn bitmap(&self, page: usize, edge: u32) -> Result<reader_core::PageBitmap> {
        if self.updates.is_closed() {
            return Err(E_ABORT.into());
        }
        let rotation = *self.view.rotations.get(page).ok_or(E_INVALIDARG)?;
        self.source
            .render(page, rotation, edge)
            .map_err(|_| Error::new(E_FAIL, format!("无法渲染第 {} 页", page + 1)))
    }
}

#[implement(IPrintDocumentSource, IPrintDocumentPageSource)]
struct Document(Arc<Job>);

impl IPrintDocumentSource_Impl for Document_Impl {}

impl IPrintDocumentPageSource_Impl for Document_Impl {
    fn GetPreviewPageCollection(
        &self,
        target: Ref<IPrintDocumentPackageTarget>,
    ) -> Result<IPrintPreviewPageCollection> {
        let create = || -> Result<_> {
            let target: IPrintPreviewDxgiPackageTarget = unsafe {
                target
                    .ok()?
                    .GetPackageTarget(&IPrintPreviewDxgiPackageTarget::IID)?
            };
            Ok(Preview {
                job: self.0.clone(),
                target: AgileReference::new(&target)?,
                device: drawing::device()?,
                paper: Mutex::new(None),
            }
            .into())
        };
        create().inspect_err(|err| self.0.fail(err))
    }

    fn MakeDocument(
        &self,
        options: Ref<IInspectable>,
        target: Ref<IPrintDocumentPackageTarget>,
    ) -> Result<()> {
        let target = target.ok()?;
        let options = options.ok()?.cast::<PrintTaskOptions>()?;
        drawing::print(&self.0, &options, target).inspect_err(|err| {
            let _ = unsafe { target.Cancel() };
            self.0.fail(err);
        })
    }
}

#[implement(IPrintPreviewPageCollection)]
struct Preview {
    job: Arc<Job>,
    target: AgileReference<IPrintPreviewDxgiPackageTarget>,
    device: windows::Win32::Graphics::Direct2D::ID2D1Device,
    paper: Mutex<Option<(PrintPageDescription, u32)>>,
}

// Windows sends JOB_PAGE_APPLICATION_DEFINED both for the first preview
// and after a change to paper size, orientation or printer.
fn preview_number(requested: u32, fallback: u32, count: u32) -> Result<u32> {
    let page = if requested == u32::MAX {
        fallback
    } else {
        requested
    };
    if (1..=count).contains(&page) {
        Ok(page)
    } else {
        Err(E_INVALIDARG.into())
    }
}

impl IPrintPreviewPageCollection_Impl for Preview_Impl {
    fn Paginate(&self, current: u32, options: Ref<IInspectable>) -> Result<()> {
        let options = options.ok()?.cast::<PrintTaskOptions>()?;
        let paper = options.GetPageDescription(1)?;
        let count = self.job.view.rotations.len() as u32;
        let initial = if self.job.current {
            self.job.view.page as u32 + 1
        } else {
            1
        };
        let number = preview_number(current, initial, count)?;
        *self.paper.lock().map_err(|_| E_FAIL)? = Some((paper, number));
        unsafe {
            self.target
                .resolve()?
                .SetJobPageCount(FinalPageCount, count)
        }
    }

    fn MakePage(&self, requested: u32, width: f32, height: f32) -> Result<()> {
        let (paper, current) = self.paper.lock().map_err(|_| E_FAIL)?.ok_or(E_FAIL)?;
        let page = preview_number(requested, current, self.job.view.rotations.len() as u32)?;
        let result = drawing::preview(
            &self.device,
            &self.job,
            &self.target.resolve()?,
            paper,
            page,
            width,
            height,
        );
        #[cfg(feature = "ui-test")]
        eprintln!("preview_draw={page} {result:?} paper={:?}", paper.PageSize);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_chosen_page_preserves_the_current_sheet_on_repagination() {
        let initial = preview_number(u32::MAX, 2, 4).unwrap();
        assert_eq!(initial, 2);
        let after_next = preview_number(3, initial, 4).unwrap();
        assert_eq!(preview_number(u32::MAX, after_next, 4).unwrap(), 3);
        assert_eq!(preview_number(1, after_next, 4).unwrap(), 1);
        assert!(preview_number(0, 1, 4).is_err());
        assert!(preview_number(5, 1, 4).is_err());
    }
}
