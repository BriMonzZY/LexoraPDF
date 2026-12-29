//! The entire lifetime of the PDFium library, document and borrowed page
//! handles is nested within run(). Only owned data leave it.
mod bookmarks;

use anyhow::{Context, Result, ensure};
use pdfium_render::prelude::*;
use reader_app::{Document, DocumentEngine, OpenError, SearchQuery, Worker};
use reader_core::{
    Bookmark, Destination, Drag, Highlight, Hit, PageBitmap, PageOffset, PageSize, RenderSpec,
    Rotation, SearchMatch, Selection,
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
};

pub fn run(worker: Worker) -> Result<()> {
    let path = std::env::current_exe()?.with_file_name("pdfium.dll");
    let pdfium = load(&path)?;
    worker.run(&mut Engine {
        pdfium: &pdfium,
        doc: None,
    });
    Ok(())
}

fn load(path: &Path) -> Result<Pdfium> {
    ensure!(path.is_absolute(), "PDFium 需要绝对路径");
    let bindings = Pdfium::bind_to_library(path)
        .context("无法加载 PDFium。请将配套的 x64 pdfium.dll 放在程序同一目录后重启。")?;
    Ok(Pdfium::new(bindings))
}

struct Engine<'a> {
    pdfium: &'a Pdfium,
    doc: Option<PdfDocument<'a>>,
}

impl<'a> Engine<'a> {
    fn doc(&self) -> Result<&PdfDocument<'a>> {
        self.doc.as_ref().context("未打开文档")
    }
}

fn config(spec: RenderSpec) -> PdfRenderConfig {
    // GPUI consumes BGRA directly. Disable the default R/B swap.
    PdfRenderConfig::new()
        .set_fixed_size(spec.w as i32, spec.h as i32)
        .rotate(
            match spec.rotation {
                Rotation::R0 => PdfPageRenderRotation::None,
                Rotation::R90 => PdfPageRenderRotation::Degrees90,
                Rotation::R180 => PdfPageRenderRotation::Degrees180,
                Rotation::R270 => PdfPageRenderRotation::Degrees270,
            },
            false,
        )
        .set_format(PdfBitmapFormat::BGRA)
        .set_reverse_byte_order(false)
}

/// Project onto a virtual grid (no bitmap allocation). PDFium accounts for
/// embedded rotation and cropping. The view applies any additional rotation.
fn highlights(
    page: &PdfPage<'_>,
    index: usize,
    segments: PdfPageTextSegments<'_>,
) -> Result<Vec<Highlight>> {
    const EDGE: i32 = 32768;
    let cfg = PdfRenderConfig::new().set_fixed_size(EDGE, EDGE);
    let fraction = |n: i32| (n as f64 / EDGE as f64).clamp(0., 1.);
    let mut boxes = Vec::new();
    for segment in segments.iter() {
        let r = segment.bounds();
        let (x1, y1) = page.points_to_pixels(r.left(), r.top(), &cfg)?;
        let (x2, y2) = page.points_to_pixels(r.right(), r.bottom(), &cfg)?;
        let rect = Highlight {
            page: index,
            left: fraction(x1.min(x2)),
            top: fraction(y1.min(y2)),
            right: fraction(x1.max(x2)),
            bottom: fraction(y1.max(y2)),
        };
        if rect.left < rect.right && rect.top < rect.bottom {
            boxes.push(rect);
        }
    }
    Ok(boxes)
}

// Run on the document thread, after PDFium has accepted the password.
// The duplicate handle points at exactly the file PDFium opened. PDFium
// seeks explicitly before each block read, and there are no simultaneous I/Os.
fn fingerprint(mut file: File, before: std::fs::Metadata) -> Result<[u8; 32]> {
    file.rewind()?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    let mut bytes = 0;
    while bytes < before.len() {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        bytes += n as u64;
    }
    let after = file.metadata()?;
    ensure!(
        bytes == before.len()
            && before.len() == after.len()
            && before.modified()? == after.modified()?,
        "读取期间文件已变化"
    );
    Ok(hash.finalize().into())
}

impl DocumentEngine for Engine<'_> {
    fn open(&mut self, path: &Path, password: Option<&str>) -> Result<Document, OpenError> {
        let source = File::open(path)
            .map_err(|_| OpenError::Failed("无法读取文件，请检查路径和访问权限。".into()))?;
        let identity = source.try_clone().ok().zip(source.metadata().ok());
        let doc = self
            .pdfium
            .load_pdf_from_reader(source, password)
            .map_err(|e| match e {
                PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
                    OpenError::Password
                }
                PdfiumError::IoError(_) => {
                    OpenError::Failed("无法读取文件，请检查路径和访问权限。".into())
                }
                _ => OpenError::Failed("无法打开文档，请确认它是完整、有效的 PDF。".into()),
            })?;
        let count = doc.pages().len();
        if !(1..=1_000_000).contains(&count) {
            return Err(OpenError::Failed("页数无效或超过限制。".into()));
        }
        self.doc = Some(doc);
        let count = count as usize;
        let first = self.measure(0, count.min(24)).map_err(|e| {
            self.close();
            OpenError::Failed(e.to_string())
        })?;
        let doc_hash = identity.and_then(|(file, before)| fingerprint(file, before).ok());
        Ok(Document {
            count,
            first,
            doc_hash,
        })
    }

    fn close(&mut self) {
        self.doc = None;
    }

    fn bookmarks(&self) -> Result<Vec<Bookmark>> {
        bookmarks::read(self.doc()?)
    }

    fn locate(&self, target: Destination) -> Result<PageOffset> {
        bookmarks::locate(self.doc()?, target)
    }

    fn measure(&self, first: usize, count: usize) -> Result<Vec<PageSize>> {
        let pages = self.doc()?.pages();
        (first..first + count)
            .map(|i| {
                let rect = pages.page_size(i as i32).context("无法读取页面尺寸")?;
                PageSize::checked(rect.width().value as f64, rect.height().value as f64)
                    .context("页面尺寸无效")
            })
            .collect()
    }

    fn render(&self, spec: RenderSpec) -> Result<PageBitmap> {
        let bytes = spec.bytes().context("页面像素数超过上限")?;
        let page = self.doc()?.pages().get(spec.page as i32)?;
        let bitmap = page.render_with_config(&config(spec))?;
        let bgra = bitmap.as_raw_bytes();
        ensure!(
            bitmap.width() == spec.w as i32
                && bitmap.height() == spec.h as i32
                && bgra.len() == bytes,
            "PDF 位图大小或行跨度异常"
        );
        let has_text = spec.thumbnail || page.text().is_ok_and(|t| !t.is_empty());
        Ok(PageBitmap {
            spec,
            bgra,
            has_text,
        })
    }

    fn select(&self, drag: Drag) -> Result<Selection> {
        let mut selection = Selection::default();
        let (a, b) = (drag.anchor, drag.head);
        let lo = a.spec.page.min(b.spec.page);
        let hi = a.spec.page.max(b.spec.page);
        ensure!(hi - lo < 64, "一次最多选择 64 页文字");
        for index in lo..=hi {
            let page = self.doc()?.pages().get(index as i32)?;
            let text = page.text()?;
            if text.is_empty() {
                continue;
            }
            let chars = text.chars();
            let locate = |hit: Hit, end: bool| -> Result<Option<usize>> {
                let (x, y) = page.pixels_to_points(
                    (hit.u * hit.spec.w as f64).round() as i32,
                    (hit.v * hit.spec.h as f64).round() as i32,
                    &config(hit.spec),
                )?;
                // Starting on white space should not select a distant word.
                let tolerance = if end { (18., 24.) } else { (3., 3.) };
                let mut ch = chars.get_char_near_point(
                    x,
                    PdfPoints::new(tolerance.0),
                    y,
                    PdfPoints::new(tolerance.1),
                );
                // Let a drag finish in the margin following a line. A blank
                // starting point must still miss, even when the end is text.
                if end && ch.is_none() {
                    let extent = page.width().value.max(page.height().value);
                    ch = chars.get_char_near_point(
                        x,
                        PdfPoints::new(extent),
                        y,
                        PdfPoints::new(24.),
                    );
                }
                Ok(ch.map(|c| c.index()))
            };
            let last = text.len() as usize - 1;
            let mut start = 0;
            let mut end = last;
            if index == a.spec.page {
                let Some(i) = locate(a, false)? else {
                    return Ok(Selection::default());
                };
                if a.spec.page > b.spec.page {
                    end = i;
                } else {
                    start = i;
                }
            }
            if index == b.spec.page {
                let Some(i) = locate(b, true)? else {
                    continue;
                };
                if b.spec.page < a.spec.page {
                    start = i;
                } else {
                    end = i;
                }
            }
            if end < start {
                std::mem::swap(&mut start, &mut end);
            }
            if !selection.text.is_empty() {
                selection.text.push_str("\r\n");
            }
            for i in start..=end {
                if let Some(ch) = chars.get(i)?.unicode_char()
                    && ch != '\0'
                {
                    selection.text.push(ch);
                }
            }

            let segments = text.segments_subset(start, end - start + 1);
            selection.boxes.extend(highlights(&page, index, segments)?);
        }
        Ok(selection)
    }

    fn search(&self, index: usize, query: &SearchQuery, limit: usize) -> Result<Vec<SearchMatch>> {
        let mut matches = Vec::new();
        if query.text.trim().is_empty() || query.text.contains('\0') {
            return Ok(matches);
        }
        let page = self.doc()?.pages().get(index as i32)?;
        let text = page.text()?;
        if !text.is_empty() {
            let options = PdfSearchOptions::new().match_case(query.match_case);
            let search = text.search(&query.text, &options)?;
            while matches.len() < limit {
                let Some(segments) = search.find_next() else {
                    break;
                };
                let boxes = highlights(&page, index, segments)?;
                if !boxes.is_empty() {
                    matches.push(SearchMatch { page: index, boxes });
                }
            }
        }
        Ok(matches)
    }
}

#[cfg(test)]
mod tests;
