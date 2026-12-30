use super::{Job, Update, page_range};
use reader_core::{MAX_EDGE, PageBitmap};
use windows::{
    Foundation::{Rect, Size},
    Graphics::Printing::{PrintPageDescription, PrintTaskOptions},
    Win32::{
        Foundation::{E_ABORT, E_FAIL, E_INVALIDARG, HMODULE},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice},
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice},
            Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
            Printing::IPrintPreviewDxgiPackageTarget,
        },
        Storage::Xps::Printing::IPrintDocumentPackageTarget,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
};
use windows_core::{Interface, Result};

pub(super) fn device() -> Result<ID2D1Device> {
    let create = |driver| {
        let mut device = None;
        unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let dxgi: IDXGIDevice = device.ok_or(E_FAIL)?.cast()?;
            D2D1CreateDevice(
                &dxgi,
                Some(&D2D1_CREATION_PROPERTIES {
                    threadingMode: D2D1_THREADING_MODE_MULTI_THREADED,
                    ..Default::default()
                }),
            )
        }
    };
    create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))
}

fn properties() -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.,
        dpiY: 96.,
        ..Default::default()
    }
}

// WinRT paper coordinates are device-independent pixels, including the
// non-printable hardware margins. Use the same placement for both targets.
fn placement(area: Rect, width: u32, height: u32) -> Result<D2D_RECT_F> {
    if area.Width <= 0. || area.Height <= 0. || width == 0 || height == 0 {
        return Err(E_INVALIDARG.into());
    }
    let scale = (area.Width / width as f32).min(area.Height / height as f32);
    let w = width as f32 * scale;
    let h = height as f32 * scale;
    let left = area.X + (area.Width - w) * 0.5;
    let top = area.Y + (area.Height - h) * 0.5;
    Ok(D2D_RECT_F {
        left,
        top,
        right: left + w,
        bottom: top + h,
    })
}

fn draw(ctx: &ID2D1DeviceContext, area: Rect, page: &PageBitmap) -> Result<()> {
    let size = D2D_SIZE_U {
        width: page.spec.w,
        height: page.spec.h,
    };
    let dest = placement(area, size.width, size.height)?;
    if page.spec.bytes() != Some(page.bgra.len()) {
        return Err(E_INVALIDARG.into());
    }
    unsafe {
        let bitmap = ctx.CreateBitmap(
            size,
            Some(page.bgra.as_ptr().cast()),
            size.width * 4,
            &properties(),
        )?;
        ctx.BeginDraw();
        ctx.Clear(Some(&D2D1_COLOR_F {
            r: 1.,
            g: 1.,
            b: 1.,
            a: 1.,
        }));
        ctx.DrawBitmap(
            &bitmap,
            Some(&dest),
            1.,
            D2D1_INTERPOLATION_MODE_LINEAR,
            None,
            None,
        );
        let done = ctx.EndDraw(None, None);
        ctx.SetTarget(None);
        done
    }
}

fn preview_size(paper: Size, width: f32, height: f32) -> Result<(D2D_SIZE_U, f32)> {
    if [paper.Width, paper.Height, width, height]
        .iter()
        .any(|n| !n.is_finite() || *n <= 0.)
    {
        return Err(E_INVALIDARG.into());
    }
    // The shell asks for logical pixels. Leave enough detail for high-DPI
    // displays and zoom, while limiting the DXGI surface to 25 MiB.
    let edge = (width.max(height) * 2.).clamp(1536., 2560.);
    let scale = edge / paper.Width.max(paper.Height);
    let pixels = D2D_SIZE_U {
        width: (paper.Width * scale).round().max(1.) as u32,
        height: (paper.Height * scale).round().max(1.) as u32,
    };
    Ok((pixels, scale * 96.))
}

pub(super) fn preview(
    device: &ID2D1Device,
    job: &Job,
    target: &IPrintPreviewDxgiPackageTarget,
    paper: PrintPageDescription,
    number: u32,
    width: f32,
    height: f32,
) -> Result<()> {
    let (pixels, dpi) = preview_size(paper.PageSize, width, height)?;
    let page = job.bitmap(
        number.checked_sub(1).ok_or(E_INVALIDARG)? as usize,
        pixels.width.max(pixels.height),
    )?;
    unsafe {
        let ctx = device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let mut props = properties();
        props.bitmapOptions = D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        let image = ctx.CreateBitmap(pixels, None, 0, &props)?;
        ctx.SetTarget(&image);
        ctx.SetDpi(dpi, dpi);
        draw(&ctx, paper.ImageableRect, &page)?;
        target.DrawPage(number, &image.GetSurface()?, dpi, dpi)
    }
}

pub(super) fn print(
    job: &Job,
    options: &PrintTaskOptions,
    target: &IPrintDocumentPackageTarget,
) -> Result<()> {
    let count = job.view.rotations.len();
    let mut pages = Vec::new();
    let ranges = options.CustomPageRanges()?;
    for i in 0..ranges.Size()? {
        let range = ranges.GetAt(i)?;
        let first = range.FirstPageNumber()? as usize;
        let last = range.LastPageNumber()? as usize;
        pages.push(page_range(first, last, count).ok_or(E_INVALIDARG)?);
    }
    if pages.is_empty() {
        pages.push(0..count);
    }
    let total = pages.iter().map(std::ops::Range::len).sum();
    #[cfg(feature = "ui-test")]
    eprintln!("print_pages={pages:?}");
    let device = device()?;
    let wic: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
    let control = unsafe { device.CreatePrintControl(&wic, target, None)? };
    let ctx = unsafe { device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };
    for (index, number) in pages.into_iter().flatten().enumerate() {
        job.updates
            .send(Update::Page(index + 1, total))
            .map_err(|_| E_ABORT)?;
        let paper = options.GetPageDescription(number as u32 + 1)?;
        let page = job.bitmap(number, MAX_EDGE)?;
        if job.updates.is_closed() {
            return Err(E_ABORT.into());
        }
        unsafe {
            let commands = ctx.CreateCommandList()?;
            ctx.SetTarget(&commands);
            draw(&ctx, paper.ImageableRect, &page)?;
            commands.Close()?;
            let size = D2D_SIZE_F {
                width: paper.PageSize.Width,
                height: paper.PageSize.Height,
            };
            control.AddPage(&commands, size, None, None, None)?;
        }
    }
    if job.updates.is_closed() {
        return Err(E_ABORT.into());
    }
    unsafe { control.Close() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_and_print_center_in_the_same_imageable_area() {
        let area = Rect {
            X: 12.,
            Y: 36.,
            Width: 720.,
            Height: 960.,
        };
        let normal = placement(area, 600, 1200).unwrap();
        assert_eq!(
            (normal.left, normal.top, normal.right, normal.bottom),
            (132., 36., 612., 996.)
        );
        assert_eq!(placement(area, 1500, 3000).unwrap(), normal);
        let rotated = placement(area, 1200, 600).unwrap();
        assert_eq!(
            (rotated.left, rotated.top, rotated.right, rotated.bottom),
            (12., 336., 732., 696.)
        );
        assert!(placement(Rect::default(), 800, 900).is_err());
    }

    #[test]
    fn preview_retains_paper_dimensions_in_dips_and_bounds_memory() {
        let sheet = Size {
            Width: 768.,
            Height: 1024.,
        };
        for (w, h) in [(360., 480.), (768., 1024.), (18000., 24000.)] {
            let (pixels, dpi) = preview_size(sheet, w, h).unwrap();
            assert!((1536..=2560).contains(&pixels.height));
            assert_eq!(pixels.width as f32 * 96. / dpi, sheet.Width);
            assert_eq!(pixels.height as f32 * 96. / dpi, sheet.Height);
        }
        assert!(preview_size(sheet, 0., 1.).is_err());
        assert!(preview_size(sheet, f32::NAN, 500.).is_err());
    }
}
