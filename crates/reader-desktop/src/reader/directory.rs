use super::*;
use gpui_kit::component::tooltip::Tooltip;
use reader_core::Bookmark;

pub(super) const HEADER: f64 = 44.;
const TREE_ROW: f64 = 34.;
const INSET: f64 = 6.;
const MIN_WIDTH: f64 = 144.;
const MIN_PAPER_WIDTH: f64 = 360.;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Tab {
    #[default]
    Thumbnails,
    Outline,
}

#[derive(Default)]
pub(super) struct Directory {
    pub tab: Tab,
    thumbnails_width: Option<f64>,
    outline_width: Option<f64>,
    max_width: Option<f64>,
    thumbnails_y: f64,
    outline_y: f64,
    tree: Option<Outline>,
    error: Option<String>,
}

impl Directory {
    pub fn clear_document(&mut self) {
        *self = Self {
            thumbnails_width: self.thumbnails_width,
            outline_width: self.outline_width,
            ..Self::default()
        };
    }

    // A smaller window may temporarily constrain the preferred width.
    pub fn fit_to(&mut self, available: f64) {
        self.max_width = Some((available - MIN_PAPER_WIDTH).floor().max(MIN_WIDTH));
    }

    pub fn width(&self) -> f64 {
        let preferred = match self.tab {
            Tab::Thumbnails => self.thumbnails_width.unwrap_or(158.),
            Tab::Outline => self.outline_width.unwrap_or(254.),
        };
        preferred.min(self.max_width.unwrap_or(preferred))
    }

    fn preferred_width_mut(&mut self) -> &mut Option<f64> {
        match self.tab {
            Tab::Thumbnails => &mut self.thumbnails_width,
            Tab::Outline => &mut self.outline_width,
        }
    }

    pub fn resize(&mut self, width: f64) -> bool {
        let width = width
            .round()
            .clamp(MIN_WIDTH, self.max_width.unwrap_or(f64::INFINITY));
        if width == self.width() {
            return false;
        }
        *self.preferred_width_mut() = Some(width);
        true
    }

    pub fn needs_bookmarks(&self) -> bool {
        self.tab == Tab::Outline && self.tree.is_none() && self.error.is_none()
    }

    pub fn loaded(&mut self, result: Result<Vec<Bookmark>>, v: &Layout) {
        match result {
            Ok(entries) => {
                #[cfg(feature = "ui-test")]
                eprintln!("bookmarks={}", entries.len());
                self.tree = Some(Outline::new(entries));
                self.follow_tree(v.current(), v.height - HEADER);
            }
            Err(message) => self.error = Some(message.to_string()),
        }
    }

    pub fn y(&self) -> f64 {
        match self.tab {
            Tab::Thumbnails => self.thumbnails_y,
            Tab::Outline => self.outline_y,
        }
    }

    pub fn scroll_mut(&mut self) -> &mut f64 {
        match self.tab {
            Tab::Thumbnails => &mut self.thumbnails_y,
            Tab::Outline => &mut self.outline_y,
        }
    }

    fn content(&self, v: &Layout) -> f64 {
        match self.tab {
            Tab::Thumbnails => v.count() as f64 * ROW,
            Tab::Outline => self.tree.as_ref().map_or(0., |tree| {
                tree.visible().len() as f64 * TREE_ROW + 2. * INSET
            }),
        }
    }

    pub fn bar(&self, v: &Layout) -> Option<Scrollbar> {
        Scrollbar::new(v.height - HEADER, self.content(v), self.y())
    }

    pub fn clamp_scroll(&mut self, v: &Layout) {
        let max = (self.content(v) - (v.height - HEADER)).max(0.);
        *self.scroll_mut() = self.y().clamp(0., max);
    }

    pub fn follow(&mut self, current: usize, height: f64) {
        let viewport = height - HEADER;
        let start = current as f64 * ROW;
        self.thumbnails_y = self
            .thumbnails_y
            .clamp((start + ROW - viewport.max(ROW)).max(0.), start);
        self.follow_tree(current, viewport);
    }

    fn follow_tree(&mut self, current: usize, viewport: f64) {
        if let Some(tree) = &mut self.tree {
            tree.follow(current);
            if let Some(id) = tree.selected()
                && let Ok(index) = tree.visible().binary_search(&id)
            {
                let top = INSET + index as f64 * TREE_ROW;
                self.outline_y = self
                    .outline_y
                    .clamp((top + TREE_ROW - viewport.max(TREE_ROW)).max(0.), top);
            }
        }
    }
}

impl Reader {
    pub(super) fn directory_divider(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let accent = palette(cx).accent;
        let active = matches!(self.gesture, Some(Gesture::ResizeDirectory { .. }));
        // The scrollbar thumb ends 5 px before the seam. Keep its full width clickable.
        row()
            .id("directory-divider")
            .group("directory-divider")
            .role(Role::Splitter)
            .aria_label("调整目录宽度")
            .absolute()
            .left(p(self.directory.width() - 4.))
            .top_0()
            .bottom_0()
            .w(p(8.))
            .justify_center()
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                div()
                    .w(p(2.))
                    .h_full()
                    .group_hover("directory-divider", move |d| d.bg(accent))
                    .when(active, |d| d.bg(accent)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    w.focus(&s.focus, cx);
                    if e.click_count == 2 {
                        *s.directory.preferred_width_mut() = None;
                        s.gesture = None;
                    } else {
                        s.gesture = Some(Gesture::ResizeDirectory {
                            offset: num(e.position.x) - s.left(),
                        });
                    }
                    cx.notify();
                }),
            )
            .test_support()
    }

    fn directory_header(&self, cx: &Context<Self>) -> Div {
        let colors = palette(cx);
        let tab = |which, id: &'static str, glyph, title: &'static str| {
            let active = self.directory.tab == which;
            row()
                .id(id)
                .flex_1()
                .h_full()
                .justify_center()
                .rounded(p(5.))
                .gap(p(4.))
                .text_size(p(12.))
                .text_color(colors.muted)
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(colors.surface)
                        .text_color(colors.accent)
                        .font_weight(FontWeight::MEDIUM)
                        .shadow_sm()
                })
                .hover(move |s| {
                    if active {
                        s
                    } else {
                        s.bg(colors.hover).text_color(colors.ink)
                    }
                })
                .child(icon(glyph, 14.))
                .child(title)
                .on_click(cx.listener(move |s, _, w, cx| {
                    w.focus(&s.focus, cx);
                    s.directory.tab = which;
                    #[cfg(feature = "ui-test")]
                    eprintln!("tab={id}");
                    cx.notify();
                }))
        };
        row()
            .w_full()
            .h(p(HEADER))
            .px(p(7.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(colors.line)
            .child(
                row()
                    .w_full()
                    .h(p(30.))
                    .p(p(2.))
                    .rounded(p(7.))
                    .bg(colors.inset)
                    .child(tab(Tab::Thumbnails, "thumbnails", "layout-grid", "缩略图"))
                    .child(tab(Tab::Outline, "outline", "list-tree", "目录树")),
            )
    }

    pub(super) fn directory_panel(&self, v: &Layout, cx: &Context<Self>) -> Div {
        let colors = palette(cx);
        let list = div()
            .relative()
            .w_full()
            .h(p(v.height - HEADER))
            .overflow_hidden();
        let list = match self.directory.tab {
            Tab::Thumbnails => self.thumbnails(v, list, &colors),
            Tab::Outline => self.outline_list(v, list, cx),
        };
        column()
            .flex_shrink_0()
            .w(p(self.directory.width()))
            .h_full()
            .bg(colors.panel)
            .border_r_1()
            .border_color(colors.line)
            .child(self.directory_header(cx))
            .child(list.children(self.scrollbar(v, ScrollTarget::Directory, &colors)))
    }

    fn outline_list(&self, v: &Layout, mut list: Div, cx: &Context<Self>) -> Div {
        let colors = palette(cx);
        let d = &self.directory;
        let Some(tree) = d.tree.as_ref().filter(|t| !t.visible().is_empty()) else {
            let msg = d.error.as_deref().unwrap_or(if d.tree.is_none() {
                "正在读取书签…"
            } else {
                "此 PDF 没有书签"
            });
            return list.child(
                column()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .gap(p(10.))
                    .text_size(p(13.))
                    .text_color(colors.muted)
                    .child(icon("book-open", 27.))
                    .child(msg.to_owned()),
            );
        };
        // Only materialise visible rows. The tab bar and scrollbar stay fixed.
        let start = ((d.outline_y - INSET) / TREE_ROW).floor() as usize;
        let count = ((v.height - HEADER) / TREE_ROW).ceil() as usize + 1;
        for (index, &id) in tree.visible().iter().enumerate().skip(start).take(count) {
            let top = INSET + index as f64 * TREE_ROW - d.outline_y;
            list = list.child(self.outline_row(tree, id, cx).absolute().top(p(top)));
        }
        list
    }

    fn outline_row(&self, tree: &Outline, id: usize, cx: &Context<Self>) -> Stateful<Div> {
        let colors = palette(cx);
        let entry = tree.entry(id);
        let open = tree.branch(id);
        let selected = tree.selected() == Some(id);
        let enabled = entry.target.is_some() || open.is_some();
        // Leave short, fully visible labels unobscured on hover.
        let title: SharedString = entry.title.clone().into();
        let page_digits = entry.target.map_or(0, |t| (t.page + 1).ilog10() + 1);
        let space = self.directory.width() - INSET - BAR_HIT - 24. - 14. - 8. * page_digits as f64;
        // Keep room for a title and page number even in a narrow, deeply nested tree.
        let step = ((space - 4. - 42.) / 7.).clamp(0., 15.);
        let indent = 4. + entry.depth.min(7) as f64 * step;
        let may_clip = title.chars().count() as f64 * 14. > space - indent;
        let marker = row()
            .id(("branch", id))
            .justify_center()
            .flex_shrink_0()
            .size(p(24.))
            .rounded(p(5.))
            .text_color(if selected {
                colors.accent
            } else {
                colors.muted
            });
        let marker = if let Some(expanded) = open {
            marker
                .cursor_pointer()
                .hover(move |s| s.bg(colors.pressed))
                .child(icon(
                    if expanded {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    15.,
                ))
                .on_click(cx.listener(move |s, _, _, cx| s.activate_bookmark(id, true, cx)))
        } else {
            marker.child(icon("bookmark", 13.)).when(enabled, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |s, _, _, cx| s.activate_bookmark(id, false, cx)))
            })
        };
        let label = row()
            .id(("bookmark", id))
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(p(6.))
            .child(div().flex_1().min_w_0().truncate().child(title.clone()))
            .when_some(entry.target, |d, dest| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_size(p(12.))
                        .text_color(if selected {
                            colors.accent
                        } else {
                            colors.muted
                        })
                        .child((dest.page + 1).to_string()),
                )
            })
            .when(may_clip, |d| {
                d.tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            })
            .when(enabled, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |s, _, _, cx| s.activate_bookmark(id, false, cx)))
            });
        row()
            .id(("outline-row", id))
            .left(p(INSET))
            .right(p(BAR_HIT))
            .pl(p(indent))
            .pr(p(8.))
            .h(p(TREE_ROW - 1.))
            .rounded(p(5.))
            .text_size(p(13.))
            .when(entry.depth == 0, |d| d.font_weight(FontWeight::SEMIBOLD))
            .when(!enabled, |d| d.text_color(colors.muted))
            .when(selected, |d| {
                d.bg(colors.selected).text_color(colors.accent)
            })
            .when(enabled, |d| {
                d.hover(move |s| if selected { s } else { s.bg(colors.hover) })
            })
            .child(marker)
            .child(label)
    }

    fn activate_bookmark(&mut self, id: usize, arrow: bool, cx: &mut Context<Self>) {
        let (Some(tree), Some(v)) = (&mut self.directory.tree, &mut self.view) else {
            return;
        };
        if !arrow && let Some(target) = tree.entry(id).target {
            tree.select(id);
            v.jump_bookmark(target);
            #[cfg(feature = "ui-test")]
            eprintln!("bookmark={id} target={}", target.page + 1);
        } else {
            tree.toggle(id);
            #[cfg(feature = "ui-test")]
            eprintln!("toggle={id} rows={}", tree.visible().len());
        }
        cx.notify();
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{HEADER, INSET, ROW, Reader, TOP, TREE_ROW, Tab, p};
    use gpui_kit::{
        AppContext as _, Background, Bounds, Pixels, Result, TestAppContext, VisualTestContext,
        WindowBounds, WindowOptions, point, px, rgb, size,
    };
    use reader_app::{OpenError, history::History};
    use reader_core::{Bookmark, Destination, PageSize, RenderSpec, Selection, SelectionRequest};
    use reader_view_logic::Layout;
    use std::path::{Path, PathBuf};

    struct NoopStore;
    impl reader_app::history::HistoryStore for NoopStore {
        fn theme(&mut self) -> Result<reader_app::settings::ThemePreference> {
            Ok(Default::default())
        }
        fn save_theme(&mut self, _: reader_app::settings::ThemePreference) -> Result<()> {
            Ok(())
        }
        fn profile(&mut self) -> Result<Option<reader_app::settings::StoredProfile>> {
            Ok(None)
        }
        fn replace_profile(
            &mut self,
            _: &reader_app::settings::StoredProfile,
        ) -> Result<Option<String>> {
            Ok(None)
        }
        fn execute(
            &mut self,
            _: reader_app::history::Command,
        ) -> Result<Vec<reader_app::history::Entry>> {
            Ok(Vec::new())
        }
        fn record(
            &mut self,
            _: PathBuf,
            _: Option<reader_app::history::Fingerprint>,
            _: usize,
        ) -> Result<reader_app::history::Recorded> {
            Ok(reader_app::history::Recorded {
                id: 1,
                progress: None,
                pending_hash: None,
            })
        }
        fn save(
            &mut self,
            _: i64,
            _: reader_core::ReadingProgress,
            _: Option<reader_app::history::HashFile>,
        ) -> Result<()> {
            Ok(())
        }
    }

    struct NoopEngine;
    impl reader_app::DocumentEngine for NoopEngine {
        fn open(&mut self, _: &Path, _: Option<&str>) -> Result<reader_app::Document, OpenError> {
            unreachable!()
        }
        fn measure(&self, _: usize, _: usize) -> Result<Vec<PageSize>> {
            Ok(Vec::new())
        }
        fn bookmarks(&self) -> Result<Vec<Bookmark>> {
            Ok(Vec::new())
        }
        fn locate(&self, _: Destination) -> Result<reader_core::PageOffset> {
            Ok(reader_core::PageOffset::default())
        }
        fn render(&self, _: RenderSpec) -> Result<reader_core::PageBitmap> {
            unreachable!()
        }
        fn select(&self, _: SelectionRequest) -> Result<Selection> {
            unreachable!()
        }
        fn search(
            &self,
            _: usize,
            _: &reader_app::SearchQuery,
            _: usize,
        ) -> Result<Vec<reader_core::SearchMatch>> {
            Ok(Vec::new())
        }
        fn close(&mut self) {}
    }

    fn hover_quad_ys(cx: &mut VisualTestContext, color: u32) -> Vec<(f32, f32, f32, f32)> {
        let target: Background = rgb(color).into();
        let mut rects = Vec::new();
        cx.update(|window, _| {
            let scale = window.scale_factor();
            for quad in window.painted_quads() {
                if quad.background == target {
                    let rect = (
                        quad.bounds.origin.x.as_f32() / scale,
                        quad.bounds.origin.y.as_f32() / scale,
                        quad.bounds.size.width.as_f32() / scale,
                        quad.bounds.size.height.as_f32() / scale,
                    );
                    // GPUI slices rounded quads into multiple masked primitives sharing bounds.
                    if !rects.contains(&rect) {
                        rects.push(rect);
                    }
                }
            }
        });
        rects
    }

    fn row_center_y(index: usize) -> Pixels {
        p(TOP + HEADER + INSET + (index as f64 + 0.5) * TREE_ROW)
    }

    #[gpui_kit::test]
    fn outline_and_sidebar_hover_follows_mouse_immediately(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (commands, updates, _bg) = reader_app::start(
            |worker| {
                let mut engine = NoopEngine;
                worker.run(&mut engine);
                Ok(())
            },
            reader_ai::ChatCompletions::default(),
        );
        let (history, _storage) = History::start(|| Ok(NoopStore));
        let preferences = reader_app::settings::Preferences::new(history.clone(), reader_ai::Vault);

        let window = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(1140.), px(800.)),
                ))),
                ..Default::default()
            };
            cx.open_window(options, move |window, cx| {
                cx.new(|cx| {
                    let mut reader = Reader::new(
                        None,
                        (commands, updates),
                        history,
                        preferences,
                        Ok(Default::default()),
                        window,
                        cx,
                    );
                    let page = PageSize { w: 612., h: 792. };
                    let view = Layout::new(20, &[page; 20], 862., 687.);
                    let dest = |page| {
                        Some(Destination {
                            page,
                            left: None,
                            top: None,
                        })
                    };
                    let bookmarks = vec![
                        Bookmark {
                            title: "第一章 概述".into(),
                            depth: 0,
                            target: dest(0),
                        },
                        Bookmark {
                            title: "第二章 短标题".into(),
                            depth: 0,
                            target: dest(1),
                        },
                        Bookmark {
                            title: "第三章 这是一个会被截断并触发工具提示的超长目录标题示例".into(),
                            depth: 0,
                            target: dest(2),
                        },
                        Bookmark {
                            title: "第四章 无目标且无子级".into(),
                            depth: 0,
                            target: None,
                        },
                    ];
                    reader.directory.tab = Tab::Outline;
                    reader.directory.loaded(Ok(bookmarks), &view);
                    reader.view = Some(view);
                    reader
                })
            })
        });
        let window = cx.foreground_executor().block_test(window).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });

        // Initially no outline row is hovered.
        assert!(hover_quad_ys(&mut cx, 0xeaf2fa).is_empty());

        // Move onto short label (row 1): must redraw and highlight immediately without waiting.
        cx.simulate_mouse_move(point(px(120.), row_center_y(1)), None, Default::default());
        let ys = hover_quad_ys(&mut cx, 0xeaf2fa);
        assert_eq!(
            ys.len(),
            1,
            "short outline row should highlight immediately: {ys:?}"
        );
        assert!((ys[0].1 - (TOP + HEADER + INSET + TREE_ROW) as f32).abs() < 1.5);

        // Move onto long clipped label (row 2, which also has a tooltip): must follow immediately.
        cx.simulate_mouse_move(point(px(120.), row_center_y(2)), None, Default::default());
        let ys = hover_quad_ys(&mut cx, 0xeaf2fa);
        assert_eq!(
            ys.len(),
            1,
            "clipped outline row should highlight immediately without waiting for tooltip: {ys:?}"
        );
        assert!((ys[0].1 - (TOP + HEADER + INSET + 2. * TREE_ROW) as f32).abs() < 1.5);

        // Click row 2 to select it, then click row 1, then move straight back to row 2.
        cx.simulate_click(point(px(120.), row_center_y(2)), Default::default());
        cx.simulate_mouse_move(point(px(120.), row_center_y(1)), None, Default::default());
        cx.simulate_click(point(px(120.), row_center_y(1)), Default::default());
        cx.simulate_mouse_move(point(px(120.), row_center_y(2)), None, Default::default());
        let ys = hover_quad_ys(&mut cx, 0xeaf2fa);
        assert_eq!(
            ys.len(),
            1,
            "previously selected row should still highlight immediately on re-entry: {ys:?}"
        );
        assert!((ys[0].1 - (TOP + HEADER + INSET + 2. * TREE_ROW) as f32).abs() < 1.5);

        // Move onto disabled row (row 3) clears hover highlight.
        cx.simulate_mouse_move(point(px(120.), row_center_y(3)), None, Default::default());
        assert!(hover_quad_ys(&mut cx, 0xeaf2fa).is_empty());

        // Switch to thumbnails tab (current_page is page index 1).
        cx.simulate_click(point(px(65.), px(106.)), Default::default());
        // Hovering the active thumbnail keeps its selected style; an inactive thumbnail highlights immediately.
        cx.simulate_mouse_move(
            point(px(80.), p(TOP + HEADER + 1.5 * ROW)),
            None,
            Default::default(),
        );
        assert!(hover_quad_ys(&mut cx, 0xeaf2fa).is_empty());
        cx.simulate_mouse_move(
            point(px(80.), p(TOP + HEADER + 2.5 * ROW)),
            None,
            Default::default(),
        );
        assert_eq!(
            hover_quad_ys(&mut cx, 0xeaf2fa).len(),
            1,
            "thumbnail card should highlight immediately on hover"
        );
        // Hovering the directory scrollbar thumb highlights immediately.
        cx.simulate_mouse_move(point(px(163.), px(150.)), None, Default::default());
        assert!(
            !hover_quad_ys(&mut cx, 0x617a96).is_empty(),
            "directory scrollbar thumb should highlight immediately on hover"
        );
    }
}
