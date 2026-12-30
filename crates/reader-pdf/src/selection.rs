use super::{config, highlights};
use anyhow::{Result, ensure};
use pdfium_render::prelude::*;
use reader_core::{
    DRAG_TOLERANCE, GlyphBounds, GlyphRect, Hit, MAX_SELECTION_PAGES, RenderSpec, Selection,
    SelectionRequest, SelectionSpan, TextHitMap, TextRun,
};
use std::ops::Range;

/// Keep PDFium on the document thread. Project only the three page corners,
/// so building a map needs no per-character device conversions.
pub(super) fn hit_map(page: &PdfPage<'_>, spec: RenderSpec) -> Result<TextHitMap> {
    let cfg = config(spec);
    let corner = |x, y| -> Result<_> {
        let (x, y) = page.pixels_to_points(x, y, &cfg)?;
        Ok((x.value, y.value))
    };
    let text = page.text()?;
    let chars = text.chars();
    let mut values = Vec::with_capacity(chars.len());
    let mut map = TextHitMap {
        top_left: corner(0, 0)?,
        top_right: corner(spec.w as i32, 0)?,
        bottom_left: corner(0, spec.h as i32)?,
        rotation: spec.rotation,
        glyphs: Vec::with_capacity(chars.len()),
        ..Default::default()
    };
    for ch in chars.iter() {
        let value = ch.unicode_char();
        values.push(value.unwrap_or('\u{fffd}'));
        if value.is_none_or(|c| c.is_whitespace() || c.is_control()) {
            continue;
        }
        // The font cell covers short marks such as 一 and punctuation. Also
        // allow a little space around the ink, without adding the full
        // allowance on top of the font's existing ascenders and descenders.
        let valid = |r: &PdfRect| r.width().value > 0. && r.height().value > 0.;
        let ink = ch.tight_bounds().ok().filter(valid);
        let cell = ch.loose_bounds().ok().filter(valid);
        let Some(r) = cell.or(ink) else { continue };
        let ink = ink.unwrap_or(r);
        let pad = (r.width().value.max(r.height().value) * 0.24).clamp(2.5, 5.);
        let bounds = |r: PdfRect| GlyphRect {
            left: r.left().value,
            right: r.right().value,
            bottom: r.bottom().value,
            top: r.top().value,
        };
        let cell = bounds(r);
        let target = GlyphRect {
            left: (cell.left - 1.).min(ink.left().value - pad),
            right: (cell.right + 1.).max(ink.right().value + pad),
            bottom: (cell.bottom - 1.).min(ink.bottom().value - pad),
            top: (cell.top + 1.).max(ink.top().value + pad),
        };
        map.glyphs.push(GlyphBounds {
            index: ch.index(),
            cell,
            target,
            ink: bounds(ink),
        });
    }
    for row in reading_order(&chars, &values, page.width().value) {
        // Most rows are a single segment. On mixed rows, test neighbouring
        // visible glyphs (including the intervening spaces) once at load time.
        // This keeps separate labels on a shared baseline from filling the gap.
        let mut start = row.start;
        if text.segments_subset(row.start, row.len()).len() > 1 {
            let first = map.glyphs.partition_point(|g| g.index < row.start);
            let end = map.glyphs.partition_point(|g| g.index < row.end);
            for pair in map.glyphs[first..end].windows(2) {
                let (a, b) = (pair[0].index, pair[1].index);
                if text.segments_subset(a, b - a + 1).len() > 1 {
                    map.runs.push(TextRun {
                        characters: start..b,
                        starts_row: start == row.start,
                    });
                    start = b;
                }
            }
        }
        map.runs.push(TextRun {
            characters: start..row.end,
            starts_row: start == row.start,
        });
    }
    Ok(map)
}

fn locate(
    page: &PdfPage<'_>,
    chars: &PdfPageTextChars<'_>,
    hit: Hit,
    head: bool,
) -> Result<Option<usize>> {
    if let Some(index) = hit.character {
        return Ok((index < chars.len()).then_some(index));
    }
    let (x, y) = page.pixels_to_points(
        (hit.u * hit.spec.w as f64).round() as i32,
        (hit.v * hit.spec.h as f64).round() as i32,
        &config(hit.spec),
    )?;
    let near = |dx, dy| {
        chars
            .get_char_near_point(x, PdfPoints::new(dx), y, PdfPoints::new(dy))
            .map(|c| c.index())
    };
    // Only the moving end can snap to the margin or past the last line.
    let mut index = near(3., 3.);
    if head && index.is_none() {
        let extent = page.width().value.max(page.height().value);
        let (width, height) = DRAG_TOLERANCE;
        index = near(width, height)
            .or_else(|| near(extent, height))
            .or_else(|| near(extent, extent));
    }
    Ok(index)
}

struct Gutter {
    left_end: usize,
    right_start: usize,
    x: f32,
}

// Some producers write both columns as one PDFium line separated by a
// generated space. Require a wide gap and aligned starts on successive
// rows, so a single styled run or an indented line cannot reorder a page.
fn gutter(
    chars: &PdfPageTextChars<'_>,
    values: &[char],
    row: Range<usize>,
    width: f32,
) -> Option<Gutter> {
    let mut previous = None;
    for i in row {
        if values[i].is_whitespace() {
            continue;
        }
        if let Some(left) = previous
            && i > left + 1
        {
            let a = chars.get(left).ok()?.tight_bounds().ok()?;
            let b = chars.get(i).ok()?.tight_bounds().ok()?;
            let x = b.left().value;
            if (0.35..=0.7).contains(&(x / width))
                && x - a.right().value > (0.04 * width).max(18.)
                && (a.bottom().value - b.bottom().value).abs() < 8.
            {
                return Some(Gutter {
                    left_end: left + 1,
                    right_start: i,
                    x,
                });
            }
        }
        previous = Some(i);
    }
    None
}

fn reading_order(chars: &PdfPageTextChars<'_>, values: &[char], width: f32) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    for end in 0..=values.len() {
        if end == values.len() || matches!(values[end], '\r' | '\n') {
            if start < end {
                let row = start..end;
                rows.push((row.clone(), gutter(chars, values, row, width)));
            }
            start = end + 1;
        }
    }
    let mut order = Vec::with_capacity(rows.len());
    let mut i = 0;
    while i < rows.len() {
        let mut end = i + 1;
        if let Some(first) = &rows[i].1 {
            while end < rows.len()
                && rows[end]
                    .1
                    .as_ref()
                    .is_some_and(|g| (g.x - first.x).abs() < 12.)
            {
                end += 1;
            }
        }
        if end == i + 1 {
            order.push(rows[i].0.clone());
        } else {
            for (row, gap) in &rows[i..end] {
                order.push(row.start..gap.as_ref().unwrap().left_end);
            }
            for (row, gap) in &rows[i..end] {
                order.push(gap.as_ref().unwrap().right_start..row.end);
            }
        }
        i = end;
    }
    order
}

fn word(values: &[char], line: &Range<usize>, at: usize) -> Range<usize> {
    let letter =
        |c: char| (c.is_alphanumeric() || c == '_') && !matches!(c, '\u{3400}'..='\u{9fff}');
    let mut range = at..at + 1;
    if letter(values[at]) {
        while range.start > line.start && letter(values[range.start - 1]) {
            range.start -= 1;
        }
        while range.end < line.end && letter(values[range.end]) {
            range.end += 1;
        }
    }
    range
}

pub(super) fn resolve(doc: &PdfDocument<'_>, request: SelectionRequest) -> Result<Selection> {
    let (a, b) = match request {
        SelectionRequest::Drag { anchor, head } => (anchor, head),
        SelectionRequest::Word(hit) => (hit, hit),
    };
    let lo = a.spec.page.min(b.spec.page);
    let hi = a.spec.page.max(b.spec.page);
    ensure!(
        hi - lo < MAX_SELECTION_PAGES,
        "一次最多选择 {MAX_SELECTION_PAGES} 页文字"
    );
    let mut selected = Selection {
        reversed: a.spec.page > b.spec.page,
        ..Selection::default()
    };
    for index in lo..=hi {
        let page = doc.pages().get(index as i32)?;
        let text = page.text()?;
        if text.is_empty() {
            if index == a.spec.page {
                return Ok(Selection::default());
            }
            continue;
        }
        let chars = text.chars();
        // Keep exactly one slot per PDFium index, including generated CR/LF.
        let values: Vec<_> = chars
            .iter()
            .map(|c| c.unicode_char().unwrap_or('\u{fffd}'))
            .collect();
        let rows = reading_order(&chars, &values, page.width().value);
        let Some(last) = rows.last() else {
            if index == a.spec.page {
                return Ok(Selection::default());
            }
            continue;
        };
        let position = |hit, head| -> Result<_> {
            let Some(at) = locate(&page, &chars, hit, head)? else {
                return Ok(None);
            };
            if let Some(row) = rows.iter().position(|r| r.contains(&at)) {
                return Ok(Some((row, at)));
            }
            // PDFium can return the generated space at a gutter or the CR
            // after punctuation. These separators have no box of their own.
            // Resolve in PDF index order, even if rows were reordered above.
            Ok(rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r.end <= at)
                .max_by_key(|(_, r)| r.end)
                .map(|(row, r)| (row, r.end - 1)))
        };
        let mut from = (0, rows[0].start);
        let mut to = (rows.len() - 1, last.end - 1);
        if index == a.spec.page {
            let Some(anchor) = position(a, false)? else {
                return Ok(Selection::default());
            };
            if selected.reversed {
                to = anchor
            } else {
                from = anchor
            }
        }
        if matches!(request, SelectionRequest::Word(_)) {
            let range = word(&values, &rows[from.0], from.1);
            from.1 = range.start;
            to = (from.0, range.end - 1);
        } else if index == b.spec.page {
            let Some(head) = position(b, true)? else {
                continue;
            };
            if selected.reversed {
                from = head
            } else {
                to = head
            }
            if to < from {
                std::mem::swap(&mut from, &mut to);
                selected.reversed = true;
            }
        }
        for (row, range) in rows.iter().enumerate().take(to.0 + 1).skip(from.0) {
            let start = if row == from.0 { from.1 } else { range.start };
            let end = if row == to.0 { to.1 + 1 } else { range.end };
            let run = &values[start..end];
            if run.iter().all(|c| *c == '\0' || c.is_whitespace()) {
                continue;
            }
            if !selected.text.is_empty() {
                selected.text.push_str("\r\n");
            }
            let offset = selected.text.len();
            selected.text.extend(run.iter().filter(|&&c| c != '\0'));
            selected.spans.push(SelectionSpan {
                page: index,
                characters: start..end,
                bytes: offset..selected.text.len(),
            });
            selected.boxes.extend(highlights(
                &page,
                index,
                text.segments_subset(start, end - start),
            )?);
        }
    }
    Ok(selected)
}
