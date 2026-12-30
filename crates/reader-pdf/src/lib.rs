//! The entire lifetime of the PDFium library, document and borrowed page
//! handles is nested within run(). Only owned data leave it.
mod bookmarks;
mod fingerprint;
mod selection;

use anyhow::{Context, Result, ensure};
use pdfium_render::prelude::*;
use reader_app::{Document, DocumentEngine, OpenError, SearchQuery, Worker};
use reader_core::{
    Bookmark, Destination, HIGHLIGHT_GRID, Highlight, PageBitmap, PageOffset, PageSize, RenderSpec,
    Rotation, SearchMatch, Selection, SelectionRequest,
};
use std::{fs::File, path::Path};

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
        // Keep the same high-quality rasterization mode at every zoom level.
        // Some PDFs select a lower-quality screen mode unless print quality
        // is requested explicitly.
        .use_print_quality(true)
        .set_text_smoothing(true)
        .set_image_smoothing(true)
        .set_path_smoothing(true)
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
    let cfg = PdfRenderConfig::new().set_fixed_size(HIGHLIGHT_GRID, HIGHLIGHT_GRID);
    let fraction = |n: i32| (n as f64 / HIGHLIGHT_GRID as f64).clamp(0., 1.);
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

impl DocumentEngine for Engine<'_> {
    fn open(&mut self, path: &Path, password: Option<&str>) -> Result<Document, OpenError> {
        let source = File::open(path)
            .map_err(|_| OpenError::Failed("无法读取文件，请检查路径和访问权限。".into()))?;
        let identity = fingerprint::Source::capture(&source);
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
        let permissions = doc.permissions();
        let print_dpi = if permissions.can_print_high_quality().unwrap_or(false) {
            Some(300)
        } else if permissions.can_print_only_low_quality().unwrap_or(false) {
            Some(150)
        } else {
            None
        };
        self.doc = Some(doc);
        let count = count as usize;
        let first = self.measure(0, count.min(24)).map_err(|e| {
            self.close();
            OpenError::Failed(e.to_string())
        })?;
        Ok(Document {
            count,
            first,
            print_dpi,
            fingerprint: identity.and_then(fingerprint::Source::identify),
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
        let text = if spec.thumbnail {
            Default::default()
        } else {
            // Text extraction failures must not hide an otherwise readable image.
            selection::hit_map(&page, spec).unwrap_or_default()
        };
        Ok(PageBitmap { spec, bgra, text })
    }

    fn select(&self, request: SelectionRequest) -> Result<Selection> {
        selection::resolve(self.doc()?, request)
    }

    fn search(&self, index: usize, query: &SearchQuery, limit: usize) -> Result<Vec<SearchMatch>> {
        let mut matches = Vec::new();
        if query.text.trim().is_empty() || query.text.contains('\0') {
            return Ok(matches);
        }
        let page = self.doc()?.pages().get(index as i32)?;
        let text = page.text()?;
        if !text.is_empty() {
            let options = PdfSearchOptions::new()
                .match_case(query.match_case)
                .match_whole_word(query.whole_word);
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
