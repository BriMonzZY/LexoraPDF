use super::Update;
use anyhow::{Context, Result, ensure};
use reader_app::PrintSource;
use reader_core::{PageBitmap, ReadingProgress};
use std::{ops::Range, ptr};
use tokio::sync::mpsc::Sender;
use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, GetLastError, GlobalFree},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteDC, GetDeviceCaps, HALFTONE,
        HDC, HORZRES, LOGPIXELSX, LOGPIXELSY, SRCCOPY, SetBrushOrgEx, SetStretchBltMode,
        StretchDIBits, VERTRES,
    },
    Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::Controls::Dialogs::{
        PD_CURRENTPAGE, PD_HIDEPRINTTOFILE, PD_NOSELECTION, PD_PAGENUMS, PD_RESULT_PRINT,
        PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEXW, PRINTPAGERANGE, PrintDlgExW,
        START_PAGE_GENERAL,
    },
};

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct Printer {
    dc: HDC,
    started: bool,
}

impl Drop for Printer {
    fn drop(&mut self) {
        unsafe {
            if self.started {
                AbortDoc(self.dc);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

pub(super) fn print(
    owner: isize,
    name: &str,
    view: ReadingProgress,
    current: bool,
    source: PrintSource,
    updates: &Sender<Update>,
) -> Result<bool> {
    ensure!(
        unsafe { CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) } >= 0,
        "无法初始化打印服务"
    );
    let _apartment = Apartment;
    let mut ranges = [PRINTPAGERANGE::default(); 100];
    let count = view.rotations.len();
    let mut dialog = PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: owner as _,
        // The driver owns copies and collation. Only submit each page once.
        Flags: PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOSELECTION | PD_HIDEPRINTTOFILE,
        nMinPage: 1,
        nMaxPage: count as u32,
        nMaxPageRanges: ranges.len() as u32,
        lpPageRanges: ranges.as_mut_ptr(),
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    };
    if current {
        // The modern Windows dialog does not always offer a current-page option.
        // Preselect the actual page number so the user can check it before printing.
        let number = view.page as u32 + 1;
        ranges[0] = PRINTPAGERANGE {
            nFromPage: number,
            nToPage: number,
        };
        dialog.Flags |= PD_PAGENUMS;
        dialog.nPageRanges = 1;
    }
    // The page-range buffer lives through the call. The returned DC owns
    // its printer settings independently of the two global handles.
    let hr = unsafe { PrintDlgExW(&mut dialog) };
    let mut printer = Printer {
        dc: dialog.hDC,
        started: false,
    };
    unsafe {
        if !dialog.hDevMode.is_null() {
            GlobalFree(dialog.hDevMode);
        }
        if !dialog.hDevNames.is_null() {
            GlobalFree(dialog.hDevNames);
        }
    }
    ensure!(hr == 0, "无法打开打印对话框，请检查打印机");
    if dialog.dwResultAction != PD_RESULT_PRINT || updates.is_closed() {
        return Ok(false);
    }
    ensure!(!printer.dc.is_null(), "无法连接到打印机");
    let selected = ranges
        .get(..dialog.nPageRanges as usize)
        .context("页码范围无效")?;
    let pages = page_ranges(dialog.Flags, selected, view.page, count)?;
    let total = pages.iter().map(Range::len).sum();
    #[cfg(feature = "ui-test")]
    eprintln!("print_pages={pages:?}");
    let title: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let info = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: title.as_ptr(),
        ..Default::default()
    };
    if unsafe { StartDocW(printer.dc, &info) } <= 0 {
        if unsafe { GetLastError() } == ERROR_CANCELLED {
            return Ok(false);
        }
        anyhow::bail!("无法创建打印任务");
    }
    printer.started = true;
    for (i, page) in pages.into_iter().flatten().enumerate() {
        if updates.blocking_send(Update::Page(i + 1, total)).is_err() {
            return Ok(false);
        }
        let bitmap = source
            .page(page, view.rotations[page])
            .with_context(|| format!("无法渲染第 {} 页", page + 1))?;
        if updates.is_closed() {
            return Ok(false);
        }
        printer
            .draw(&bitmap)
            .with_context(|| format!("无法打印第 {} 页", page + 1))?;
    }
    if updates.is_closed() {
        return Ok(false);
    }
    ensure!(unsafe { EndDoc(printer.dc) } > 0, "无法提交打印任务");
    printer.started = false;
    Ok(true)
}

// Convert the dialog's one-based inclusive ranges to document indices.
fn page_ranges(
    flags: u32,
    ranges: &[PRINTPAGERANGE],
    current: usize,
    count: usize,
) -> Result<Vec<Range<usize>>> {
    let mut pages = Vec::new();
    if flags & PD_CURRENTPAGE != 0 {
        ensure!(current < count, "当前页无效");
        pages.push(current..current + 1);
    } else if flags & PD_PAGENUMS != 0 {
        ensure!(!ranges.is_empty(), "未选择打印页码");
        for range in ranges {
            let (first, last) = (range.nFromPage as usize, range.nToPage as usize);
            ensure!(first >= 1 && first <= last && last <= count, "页码范围无效");
            pages.push(first - 1..last);
        }
    } else {
        pages.push(0..count);
    }
    Ok(pages)
}

impl Printer {
    fn draw(&self, bitmap: &PageBitmap) -> Result<()> {
        let dc = self.dc;
        let caps = |index| unsafe { GetDeviceCaps(dc, index as i32) };
        let (w, h) = (bitmap.spec.w as i32, bitmap.spec.h as i32);
        ensure!(
            bitmap.spec.bytes() == Some(bitmap.bgra.len()),
            "打印位图无效"
        );
        ensure!(unsafe { StartPage(dc) } > 0, "打印机无法开始新页");
        let (x, y, width, height) = fit(
            (w, h),
            (caps(HORZRES), caps(VERTRES)),
            (caps(LOGPIXELSX), caps(LOGPIXELSY)),
        )?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // PDFium BGRA rows run top to bottom.
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // BI_RGB at 32 bpp has the same BGR byte order and row stride.
        unsafe {
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, ptr::null_mut());
            let lines = StretchDIBits(
                dc,
                x,
                y,
                width,
                height,
                0,
                0,
                w,
                h,
                bitmap.bgra.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ensure!(lines > 0, "打印机未接收页面");
            ensure!(EndPage(dc) > 0, "无法完成打印页");
        }
        Ok(())
    }
}

// Center in the printable area, preserving physical aspect ratio even
// when the printer has different horizontal and vertical resolutions.
fn fit(
    (w, h): (i32, i32),
    (pw, ph): (i32, i32),
    (dx, dy): (i32, i32),
) -> Result<(i32, i32, i32, i32)> {
    ensure!(pw > 0 && ph > 0 && dx > 0 && dy > 0, "打印机纸张尺寸无效");
    let (x, y) = (w as f64 * dx as f64, h as f64 * dy as f64);
    let scale = (pw as f64 / x).min(ph as f64 / y);
    let width = ((x * scale).round() as i32).clamp(1, pw);
    let height = ((y * scale).round() as i32).clamp(1, ph);
    Ok(((pw - width) / 2, (ph - height) / 2, width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_pages_are_inclusive_and_current_is_zero_based() {
        let span = |first, last| PRINTPAGERANGE {
            nFromPage: first,
            nToPage: last,
        };
        let ranges = [span(1, 2), span(4, 4)];
        let pages = |flags| {
            page_ranges(flags, &ranges, 2, 4)
                .unwrap()
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        };
        assert_eq!(pages(PD_RETURNDC), [0, 1, 2, 3]);
        assert_eq!(pages(PD_CURRENTPAGE), [2]);
        assert_eq!(pages(PD_PAGENUMS), [0, 1, 3]);
        for range in [span(0, 1), span(2, 1), span(4, 5)] {
            assert!(page_ranges(PD_PAGENUMS, &[range], 2, 4).is_err());
        }
        assert!(page_ranges(PD_PAGENUMS, &[], 2, 4).is_err());
    }

    #[test]
    fn fit_preserves_aspect_ratio_on_square_and_rectangular_printer_pixels() {
        assert_eq!(
            fit((1200, 600), (2400, 3200), (600, 600)).unwrap(),
            (0, 1000, 2400, 1200)
        );
        assert_eq!(
            fit((600, 1200), (2400, 3200), (600, 600)).unwrap(),
            (400, 0, 1600, 3200)
        );
        assert_eq!(
            fit((600, 1200), (1200, 3200), (300, 600)).unwrap(),
            (200, 0, 800, 3200)
        );
        assert!(fit((100, 100), (2400, 0), (600, 600)).is_err());
    }
}
