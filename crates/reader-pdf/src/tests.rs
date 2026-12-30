use super::*;
use reader_core::{
    DragPreview, Hit,
    SelectionRequest::{Drag, Word},
    TextHitMap,
};

fn hit(page: usize, x: f64, y: f64, scale: f64) -> Hit {
    let (w, h) = [(612., 792.), (540., 620.), (680., 420.)][page];
    Hit {
        spec: RenderSpec::fit(
            page,
            w * scale,
            h * scale,
            reader_core::MAX_PAGE_BYTES,
            false,
        )
        .0,
        u: x / w,
        v: y / h,
        character: None,
    }
}

// Check transient cached geometry and character counts against PDFium itself.
fn check_preview(engine: &Engine<'_>, maps: &[&TextHitMap], anchor: Hit, head: Hit) -> Result<()> {
    let cached = |page| maps.get(page).copied();
    let anchor = cached(anchor.spec.page).unwrap().snap(anchor).unwrap();
    let head = cached(head.spec.page).unwrap().snap(head).unwrap_or(head);
    let preview = DragPreview::new(anchor, head, cached).unwrap();
    let exact = engine.select(Drag { anchor, head })?;
    assert_eq!(preview.characters, Some(exact.text.chars().count()));
    assert_eq!(preview.boxes.len(), exact.boxes.len(), "{exact:?}");
    for (a, b) in preview.boxes.iter().zip(&exact.boxes) {
        assert_eq!(a.page, b.page);
        for (x, y) in [
            (a.left, b.left),
            (a.right, b.right),
            (a.top, b.top),
            (a.bottom, b.bottom),
        ] {
            assert!(
                (x - y).abs() <= 1. / HIGHLIGHT_GRID as f64,
                "{a:?} vs {b:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn packaged_pdfium_real_pixels_text_and_geometry() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pdfium = load(&root.join("packaging/windows/pdfium-x64/pdfium.dll"))?;
    let mut engine = Engine {
        pdfium: &pdfium,
        doc: None,
    };
    assert!(engine.open(&root.join("Cargo.toml"), None).is_err());
    let doc = engine
        .open(&root.join("tests/fixtures/reader.pdf"), None)
        .unwrap();
    assert_eq!(doc.count, 4);
    assert_eq!(doc.print_dpi, Some(300));
    assert!(engine.bookmarks()?.is_empty());
    assert_eq!(doc.first[2], PageSize { w: 680., h: 420. });
    let bitmap = engine.render(hit(0, 0., 0., 1.).spec)?;
    assert_eq!(bitmap.bgra.len(), 612 * 792 * 4);
    let snap = |x, y| bitmap.text.snap(hit(0, x, y, 1.));
    assert!(snap(52., 216.).is_none()); // between lines
    assert!(snap(560., 203.).is_none()); // right margin
    assert!(snap(52., 45.).is_none()); // blue square
    let start = snap(45.5, 203.).unwrap(); // just before the first A
    let above = snap(92., 194.).unwrap(); // above the ink of the lowercase e
    check_preview(&engine, &[&bitmap.text], start, above)?;
    check_preview(&engine, &[&bitmap.text], above, start)?;
    check_preview(&engine, &[&bitmap.text], start, hit(0, 560., 203., 1.))?;
    // The shorter second line must still win in the right margin.
    check_preview(&engine, &[&bitmap.text], start, hit(0, 434., 227., 1.))?;
    assert_eq!(engine.select(Word(above))?.text, "page");
    assert_eq!(
        engine
            .select(Drag {
                anchor: start,
                head: above
            })?
            .text,
        "A page"
    );
    assert_eq!(
        engine
            .select(Drag {
                anchor: above,
                head: start
            })?
            .text,
        "A page"
    );
    // Both halves of the space are usable, without capturing the next letter.
    assert_eq!(engine.select(Word(snap(60., 203.).unwrap()))?.text, "A");
    assert_eq!(engine.select(Word(snap(62., 203.).unwrap()))?.text, "page");
    for x in 49..=318 {
        assert!(snap(x as f64, 203.).is_some(), "gap at x={x}");
    }
    let thumb = engine.render(RenderSpec {
        thumbnail: true,
        ..hit(0, 0., 0., 0.15).spec
    })?;
    assert!(thumb.text.glyphs.is_empty());
    let chinese = engine.render(hit(1, 0., 0., 1.5).spec)?;
    let han = |x, y| chinese.text.snap(hit(1, x, y, 1.5));
    assert_eq!(engine.select(Word(han(41., 178.).unwrap()))?.text, "沿");
    assert_eq!(engine.select(Word(han(156., 184.).unwrap()))?.text, "一");
    assert_eq!(engine.select(Word(han(166., 178.).unwrap()))?.text, "行");
    assert_eq!(engine.select(Word(han(190., 175.).unwrap()))?.text, "。");
    assert!(han(240., 178.).is_none());
    let landscape = engine.render(hit(2, 0., 0., 1.).spec)?;
    assert!(landscape.text.snap(hit(2, 46., 195., 1.)).is_some());
    assert!(landscape.text.snap(hit(2, 460., 195., 1.)).is_none());
    let maps = [&bitmap.text, &chinese.text, &landscape.text];
    check_preview(
        &engine,
        &maps,
        hit(1, 50., 178., 1.5),
        hit(1, 156., 209., 1.5),
    )?;
    check_preview(
        &engine,
        &maps,
        hit(2, 46., 195., 1.),
        hit(2, 112., 195., 1.),
    )?;
    let a = hit(0, 110., 227., 1.);
    let b = hit(1, 50., 178., 1.5);
    check_preview(&engine, &maps, a, b)?;
    check_preview(&engine, &maps, b, a)?;
    // The anchor can leave the cache during auto-scroll. Keep painting the
    // head without presenting a partial character count as the total.
    let partial = DragPreview::new(start, han(50., 178.).unwrap(), |page| {
        (page == 1).then_some(&chinese.text)
    })
    .unwrap();
    assert!(partial.characters.is_none());
    assert!(partial.boxes.iter().all(|r| r.page == 1));
    assert!(DragPreview::new(start, above, |_| None).is_none());
    let mut too_far = above;
    too_far.spec.page = reader_core::MAX_SELECTION_PAGES;
    assert!(DragPreview::new(start, too_far, |_| Some(&bitmap.text)).is_none());
    let offset = (45 * 612 + 52) * 4;
    assert_eq!(&bitmap.bgra[offset..offset + 4], &[193, 100, 18, 255]);
    let query = |s: &str, match_case| SearchQuery {
        id: 1,
        text: s.into(),
        match_case,
        whole_word: false,
    };
    let hits = engine.search(0, &query("A PAGE IS", false), 20)?;
    assert_eq!(hits.len(), 1);
    let word = hits[0].boxes[0];
    assert!((word.left * 612. - 49.).abs() < 2. && (word.top * 792. - 197.).abs() < 3.);
    assert!(engine.search(0, &query("A PAGE IS", true), 20)?.is_empty());
    // The first page contains “Reading”, “read.”, “Read” and “reader”.
    let mut read = query("read", false);
    assert_eq!(engine.search(0, &read, 20)?.len(), 4);
    read.whole_word = true;
    assert_eq!(engine.search(0, &read, 20)?.len(), 2);
    read.match_case = true;
    assert_eq!(engine.search(0, &read, 20)?.len(), 1);
    let mut suffix = query("age", false);
    assert_eq!(engine.search(0, &suffix, 20)?.len(), 2);
    suffix.whole_word = true;
    assert!(engine.search(0, &suffix, 20)?.is_empty());
    assert_eq!(engine.search(1, &query("阅读", false), 20)?.len(), 2);
    assert_eq!(engine.search(1, &query("阅读", false), 1)?.len(), 1);
    assert!(engine.search(3, &query("page", false), 20)?.is_empty());
    let rotated_hit = engine.search(2, &query("Rotate the page", false), 20)?;
    assert_eq!(rotated_hit.len(), 1);
    assert!((rotated_hit[0].boxes[0].left * 680. - 42.).abs() < 3.);
    for rotation in [Rotation::R90, Rotation::R180, Rotation::R270] {
        let size = rotation.size(doc.first[0]);
        let spec = RenderSpec {
            rotation,
            w: size.w as u32,
            h: size.h as u32,
            ..bitmap.spec
        };
        let turned = engine.render(spec)?;
        let (x, y) = rotation.point(52. / 612., 45. / 792.);
        let at = ((y * size.h) as usize * spec.w as usize + (x * size.w) as usize) * 4;
        assert_eq!(&turned.bgra[at..at + 4], &[193, 100, 18, 255]);
        let pick = |x, y| {
            let (u, v) = rotation.point(x / 612., y / 792.);
            Hit {
                spec,
                u,
                v,
                character: None,
            }
        };
        let anchor = turned.text.snap(pick(45.5, 203.)).unwrap();
        check_preview(&engine, &[&turned.text], anchor, pick(110., 227.))?;
        assert!(turned.text.snap(pick(560., 203.)).is_none());
        let selected = engine.select(Drag {
            anchor,
            head: pick(110., 227.),
        })?;
        assert!(
            selected.text.starts_with("A page is a sequence"),
            "{rotation:?} {selected:?}"
        );
        assert_eq!(selected.boxes[0].left, word.left);
    }
    let empty = engine.render(RenderSpec {
        page: 3,
        w: 460,
        h: 350,
        thumbnail: false,
        rotation: Rotation::R0,
    })?;
    assert!(empty.text.glyphs.is_empty());
    for scale in [1., 1.5, 2.] {
        let a = hit(0, 52., 203., scale);
        let b = hit(0, 110., 227., scale);
        let forward = engine.select(Drag { anchor: a, head: b })?;
        let backward = engine.select(Drag { anchor: b, head: a })?;
        let margin = engine.select(Drag {
            anchor: a,
            head: hit(0, 560., 203., scale),
        })?;
        assert!(margin.text.ends_with("decisions."), "{margin:?}");
        assert_eq!(forward.text, backward.text);
        assert!(!forward.reversed && backward.reversed);
        assert_eq!(engine.select(Word(hit(0, 80., 203., scale)))?.text, "page");
        assert!(
            forward
                .text
                .starts_with("A page is a sequence of small decisions.\r\nEach line"),
            "{forward:?}"
        );
        assert_eq!(forward.boxes.len(), 2);
        assert!((forward.boxes[0].left * 612. - 49.).abs() < 2.);
        assert!((forward.boxes[0].top * 792. - 197.).abs() < 3.);
        let chinese = engine.select(Drag {
            anchor: hit(1, 50., 178., scale),
            head: hit(1, 156., 209., scale),
        })?;
        assert!(
            chinese.text.starts_with("沿着左栏阅读第一行。"),
            "{chinese:?}"
        );
        assert!(chinese.text.contains("第二行") && !chinese.text.contains("右栏"));
        let line = &chinese.spans[0];
        assert_eq!(line.page, 1);
        assert_eq!(&chinese.text[line.bytes.clone()], "沿着左栏阅读第一行。");
        assert_eq!(line.characters.len(), 10);
        assert_eq!(engine.select(Word(hit(1, 50., 178., scale)))?.text, "沿");
        let rotated = engine.select(Drag {
            anchor: hit(2, 46., 195., scale),
            head: hit(2, 112., 195., scale),
        })?;
        assert!(rotated.text.starts_with("Rotate"), "{rotated:?}");
        assert!((rotated.boxes[0].left * 680. - 42.).abs() < 3.);
        let across = engine.select(Drag {
            anchor: hit(1, 50., 178., scale),
            head: b,
        })?;
        assert!(across.boxes.iter().any(|r| r.page == 0) && across.text.contains("双栏阅读"));
        let down = engine.select(Drag {
            anchor: b,
            head: hit(1, 50., 178., scale),
        })?;
        assert_eq!(across.text, down.text);
        assert!(across.reversed && !down.reversed);
        assert_eq!(across.spans.last().unwrap().page, 1);
        assert!(
            engine
                .select(Drag {
                    anchor: hit(0, 1., 1., scale),
                    head: a
                })?
                .text
                .is_empty()
        );
    }
    let blank = Hit {
        spec: empty.spec,
        u: 0.5,
        v: 0.5,
        character: None,
    };
    assert!(
        engine
            .select(Drag {
                anchor: blank,
                head: hit(2, 46., 195., 1.)
            })?
            .text
            .is_empty()
    );
    engine.close();
    engine
        .open(&root.join("tests/fixtures/columns.pdf"), None)
        .unwrap();
    for dpi in [1., 1.5] {
        for zoom in [0.7, 1., 1.8] {
            let pick = |x: f64, y: f64| Hit {
                spec: RenderSpec::fit(
                    0,
                    540. * dpi * zoom,
                    400. * dpi * zoom,
                    reader_core::MAX_PAGE_BYTES,
                    false,
                )
                .0,
                u: x / 540.,
                v: y / 400.,
                character: None,
            };
            let a = pick(48., 173.);
            let b = pick(213., 205.);
            let columns = engine.render(a.spec)?;
            check_preview(&engine, &[&columns.text], a, b)?;
            check_preview(&engine, &[&columns.text], pick(400., 173.), b)?;
            let left = engine.select(Drag { anchor: a, head: b })?;
            assert!(
                left.text
                    .starts_with("Left column only.\r\nKeep these lines togethe"),
                "{left:?}"
            );
            assert_eq!(left.boxes.len(), 2);
            assert!(left.boxes.iter().all(|r| r.right < 0.5));
            assert_eq!(engine.select(Drag { anchor: b, head: a })?.text, left.text);
            let right = engine.select(Drag {
                anchor: pick(290., 173.),
                head: pick(436., 204.),
            })?;
            assert!(
                right
                    .text
                    .starts_with("Right column only.\r\nSeparate reading"),
                "{right:?}"
            );
            assert!(right.boxes.iter().all(|r| r.left > 0.5));
            for (x, end, expected) in [
                (
                    47.25,
                    218.25,
                    "Left column only.\r\nKeep these lines together.",
                ),
                (
                    289.5,
                    445.5,
                    "Right column only.\r\nSeparate reading order.",
                ),
            ] {
                let selected = engine.select(Drag {
                    anchor: pick(x, 173.25),
                    head: pick(end, 207.),
                })?;
                assert_eq!(selected.text, expected, "scale {} end {end}", dpi * zoom);
            }
            let both = engine.select(Drag {
                anchor: a,
                head: pick(400., 173.),
            })?;
            assert!(
                both.text
                    .contains("Read from top to bottom.\r\nRight column"),
                "{both:?}"
            );
        }
    }
    engine.close();
    engine
        .open(&root.join("tests/fixtures/bookmarks.pdf"), None)
        .unwrap();
    let outline = engine.bookmarks()?;
    assert_eq!(
        outline.iter().map(|b| b.depth).collect::<Vec<_>>(),
        [0, 1, 2, 1, 0, 1, 1, 0, 1, 1]
    );
    assert_eq!(
        outline
            .iter()
            .map(|b| b.target.map(|d| d.page))
            .collect::<Vec<_>>(),
        [
            Some(0),
            Some(0),
            Some(0),
            Some(0),
            Some(1),
            Some(1),
            Some(1),
            None,
            Some(2),
            Some(3)
        ]
    );
    assert_eq!(outline[2].title, "短行、中行与长行");
    assert_eq!(outline[4].title, "02 双栏阅读");
    let measure = engine.locate(outline[1].target.unwrap())?;
    assert!(
        measure.left.is_none() && (measure.top - 282. / 792.).abs() < 0.0001,
        "{measure:?}"
    );
    let text = engine.locate(outline[3].target.unwrap())?;
    assert!((text.left.unwrap() - 48. / 612.).abs() < 0.0001);
    assert!((text.top - 512. / 792.).abs() < 0.0001);
    let rotated = engine.locate(Destination {
        page: 2,
        left: Some(210.),
        top: Some(170.),
    })?;
    assert!(
        (rotated.left.unwrap() - 0.25).abs() < 0.0001 && (rotated.top - 0.5).abs() < 0.0001,
        "{rotated:?}"
    );
    engine.close();
    assert!(engine.bookmarks().is_err());
    Ok(())
}
