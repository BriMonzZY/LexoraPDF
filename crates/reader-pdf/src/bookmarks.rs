use super::*;
use std::collections::HashMap;

fn destination(bookmark: &PdfBookmark<'_>, pages: usize) -> Option<Destination> {
    use PdfDestinationViewSettings::*;

    // Only follow targets inside this document. Never launch files or URLs.
    let action = bookmark.action();
    let dest = match &action {
        Some(PdfAction::LocalDestination(go)) => go.destination().ok()?,
        Some(_) => return None,
        None => bookmark.destination()?,
    };
    let page = usize::try_from(dest.page_index().ok()?).ok()?;
    if page >= pages {
        return None;
    }
    let (left, top) = match dest.view_settings().unwrap_or(Unknown) {
        SpecificCoordinatesAndZoom(x, y, _) => (x, y),
        FitPageHorizontallyToWindow(y) | FitBoundsHorizontallyToWindow(y) => (None, y),
        FitPageVerticallyToWindow(x) | FitBoundsVerticallyToWindow(x) => (x, None),
        FitPageToRectangle(rect) => (Some(rect.left()), Some(rect.top())),
        _ => (None, None),
    };
    let value = |point: PdfPoints| point.value.is_finite().then_some(point.value);
    Some(Destination {
        page,
        left: left.and_then(value),
        top: top.and_then(value),
    })
}

pub(super) fn read(doc: &PdfDocument<'_>) -> Result<Vec<Bookmark>> {
    let pages = doc.pages().len() as usize;
    let mut entries = Vec::new();
    let mut depths = HashMap::new();
    let mut bytes = 0;
    // The PDFium wrapper walks in preorder with cycle detection. Use handles
    // as keys so duplicate titles are independent, even on the same page.
    for item in doc.bookmarks().iter() {
        let depth = item
            .parent()
            .and_then(|p| depths.get(&p))
            .map_or(0, |d| d + 1);
        let title = item.title().unwrap_or_default();
        bytes += title.len();
        ensure!(
            entries.len() < 100_000 && bytes <= 16 * 1024 * 1024,
            "书签目录过大"
        );
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        entries.push(Bookmark {
            title: if title.is_empty() {
                "未命名书签".into()
            } else {
                title
            },
            depth,
            target: destination(&item, pages),
        });
        depths.insert(item, depth);
    }
    Ok(entries)
}

/// Resolve coordinates only on click. Reading an outline must not open
/// every bookmarked page. The virtual device does not allocate a bitmap.
pub(super) fn locate(doc: &PdfDocument<'_>, target: Destination) -> Result<PageOffset> {
    const EDGE: i32 = 32768;
    let page = doc.pages().get(target.page as i32)?;
    let cfg = PdfRenderConfig::new().set_fixed_size(EDGE, EDGE);
    let (x0, y0) = page.pixels_to_points(0, 0, &cfg)?;
    let (x, y) = page.points_to_pixels(
        target.left.map(PdfPoints::new).unwrap_or(x0),
        target.top.map(PdfPoints::new).unwrap_or(y0),
        &cfg,
    )?;
    let has_left = match page.rotation()? {
        PdfPageRenderRotation::Degrees90 | PdfPageRenderRotation::Degrees270 => {
            target.top.is_some()
        }
        _ => target.left.is_some(),
    };
    let fraction = |px: i32| (px as f64 / EDGE as f64).clamp(0., 1.);
    Ok(PageOffset {
        left: has_left.then(|| fraction(x)),
        top: fraction(y),
    })
}
