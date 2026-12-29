use super::*;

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
    }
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
    assert!(engine.bookmarks()?.is_empty());
    assert_eq!(doc.first[2], PageSize { w: 680., h: 420. });
    let bitmap = engine.render(hit(0, 0., 0., 1.).spec)?;
    assert_eq!(bitmap.bgra.len(), 612 * 792 * 4);
    let offset = (45 * 612 + 52) * 4;
    assert_eq!(&bitmap.bgra[offset..offset + 4], &[193, 100, 18, 255]);
    let empty = engine.render(RenderSpec {
        page: 3,
        w: 460,
        h: 350,
        thumbnail: false,
    })?;
    assert!(!empty.has_text);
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
