use super::*;
use controls::Action;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};

const SELECTION_FILL: u32 = 0x3696ff59;
const SELECTION_OUTLINE: u32 = 0x0000005f;

// GPUI 0.3 maps ClosedHand to the arrow on Windows. While the mouse is
// captured, Windows also skips WM_SETCURSOR, so update the cursor directly.
#[cfg(windows)]
pub(super) fn sync_pan_cursor(style: CursorStyle) {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            GetCursor, HCURSOR, IDC_ARROW, IDC_IBEAM, LoadCursorW, SetCursor,
        },
    };

    // LoadCursorW returns a shared handle owned by the application module.
    thread_local! {
        static HAND: HCURSOR = unsafe {
            LoadCursorW(GetModuleHandleW(null()), windows_sys::w!("PAN_HAND"))
        };
    }
    HAND.with(|&hand| unsafe {
        let current = GetCursor();
        let next = match style {
            CursorStyle::ClosedHand => hand,
            // Only restore a cursor we set. Other controls own their hover styles.
            _ if hand.is_null() || current != hand => return,
            CursorStyle::IBeam => LoadCursorW(null_mut(), IDC_IBEAM),
            _ => LoadCursorW(null_mut(), IDC_ARROW),
        };
        if !next.is_null() && current != next {
            SetCursor(next);
            #[cfg(feature = "ui-test")]
            if std::env::var_os("LEXORA_TEST_CURSOR").is_some() && GetCursor() == next {
                eprintln!("native_cursor={style:?}");
            }
        }
    });
}

impl Reader {
    /// Returns a page image only when it has enough pixels for the current
    /// viewport. During a zoom gesture the cache still contains the previous
    /// raster for a short time. Stretching that image makes the page look
    /// blurry, so keep the loading state until the target raster arrives.
    pub(super) fn sharp_page_frame(&self, v: &Layout, page: usize) -> Option<&Frame> {
        let frame = self.cache.get(page, false)?;
        if frame.spec.rotation != v.rotation(page) {
            return None;
        }
        let target = self
            .wanted
            .iter()
            .find(|spec| !spec.thumbnail && spec.page == page)?;
        (frame.spec.w >= target.w && frame.spec.h >= target.h).then_some(frame)
    }

    pub(super) fn scrollbar(
        &self,
        v: &Layout,
        target: ScrollTarget,
        colors: &Palette,
    ) -> Option<Stateful<Div>> {
        let bar = target.bar(v, &self.directory)?;
        let active =
            matches!(self.gesture, Some(Gesture::Bar { target: held, .. }) if held == target);
        let id = match target {
            ScrollTarget::Directory => "scrollbar-directory",
            ScrollTarget::Vertical => "scrollbar-vertical",
            ScrollTarget::Horizontal => "scrollbar-horizontal",
        };
        let thumb = div()
            .id(id)
            .absolute()
            .bg(if active {
                colors.accent
            } else {
                rgba(0x7b8b9cc0)
            })
            .cursor_pointer()
            .rounded_full()
            .hover(move |s| if active { s } else { s.bg(rgb(0x617a96)) });
        Some(if target == ScrollTarget::Horizontal {
            thumb
                .bottom(p(4.))
                .left(p(bar.start))
                .w(p(bar.length))
                .h(p(6.))
        } else {
            thumb
                .right(p(4.))
                .top(p(bar.start))
                .w(p(6.))
                .h(p(bar.length))
        })
    }

    pub(super) fn thumbnails(&self, v: &Layout, mut list: Div, colors: &Palette) -> Div {
        let colors = *colors;
        for page in self.thumb_pages(v) {
            let active = page == v.current();
            let (w, h) = self.thumb(v, page);
            let mut tile = div().w(p(w)).h(p(h)).bg(rgb(0xffffff)).shadow_sm();
            if let Some(frame) = self.cache.get(page, true)
                && frame.spec.rotation == v.rotation(page)
            {
                tile = tile.child(
                    img(frame.image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                );
            }
            let card = column()
                .id(("thumbnail", page))
                .absolute()
                .items_center()
                .justify_center()
                .gap(p(4.))
                .top(p(page as f64 * ROW - self.directory.y()))
                .w_full()
                .h(p(ROW))
                .cursor_pointer()
                .text_color(if active { colors.accent } else { colors.muted })
                .hover(move |s| if active { s } else { s.bg(colors.hover) })
                .when(active, |s| {
                    s.bg(colors.selected).child(
                        div()
                            .absolute()
                            .left_0()
                            .top(p((ROW - 40.) / 2.))
                            .w(p(3.))
                            .h(p(40.))
                            .rounded_full()
                            .bg(colors.accent),
                    )
                })
                .child(
                    div()
                        .border_2()
                        .rounded(p(4.))
                        .p(p(2.))
                        .border_color(if active { colors.accent } else { colors.line })
                        .child(tile),
                )
                .child(
                    div()
                        .text_size(p(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .child((page + 1).to_string()),
                );
            list = list.child(card);
        }
        list
    }

    fn page(&self, v: &Layout, page: usize) -> Div {
        let r = v.rect(page);
        let mut layer = div()
            .absolute()
            .left(p(r.x))
            .top(p(r.y))
            .w(p(r.w))
            .h(p(r.h))
            .bg(rgb(0xffffff))
            .shadow_md()
            .overflow_hidden();
        // Fit modes change the raster size during resizing. Keep the
        // page visible until its replacement arrives, but never hit-test a preview.
        let failed = self.failed.iter().any(|k| k.page == page && !k.thumbnail);
        let frame = if matches!(v.zoom, Zoom::Width | Zoom::Height) && !failed {
            self.cache
                .get(page, false)
                .filter(|f| f.spec.rotation == v.rotation(page))
        } else {
            self.sharp_page_frame(v, page)
        };
        if let Some(frame) = frame {
            layer = layer.child(
                img(frame.image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            );
        } else {
            layer = layer.child(
                row()
                    .h_full()
                    .justify_center()
                    .text_color(rgb(0x576b83))
                    .child(if failed {
                        "无法渲染此页"
                    } else {
                        "正在渲染…"
                    }),
            );
        }
        // Paint all text overlays in a single pass, with no layout node per hit.
        let mut marks = Vec::new();
        let rotation = v.rotation(page);
        let start = self.find.matches.partition_point(|m| m.page < page);
        for (i, hit) in self
            .find
            .matches
            .iter()
            .enumerate()
            .skip(start)
            .take_while(|(_, m)| m.page == page)
        {
            let color = if i == self.find.active {
                0xff8a0078
            } else {
                0xffdf0068
            };
            for &rect in &hit.boxes {
                let rect = rotation.highlight(rect);
                if r.y + rect.bottom * r.h >= 0. && r.y + rect.top * r.h <= v.height {
                    marks.push((rect, color));
                }
            }
        }
        let boxes = self
            .preview
            .as_ref()
            .map_or(&self.selection.boxes, |p| &p.boxes);
        let selection = v.selection_region(page, boxes, self.dpi);
        if !marks.is_empty() || !selection.fill.is_empty() {
            #[cfg(feature = "ui-test")]
            let trace = ((self.preview.is_some() || self.resolved == self.revision)
                && !selection.fill.is_empty()
                && std::env::var_os("LEXORA_TEST_SELECTION").is_some())
            .then_some((self.revision, self.selection_started));
            layer = layer.child(
                gpui_kit::canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        for (rect, color) in marks {
                            let origin =
                                bounds.origin + point(p(rect.left * r.w), p(rect.top * r.h - 1.));
                            let extent = size(
                                p((rect.right - rect.left) * r.w),
                                p((rect.bottom - rect.top) * r.h + 2.),
                            );
                            w.paint_quad(fill(Bounds::new(origin, extent), rgba(color)));
                        }
                        let page_origin = w.pixel_snap_point(bounds.origin);
                        for (rects, color) in [
                            (selection.fill, SELECTION_FILL),
                            (selection.outline, SELECTION_OUTLINE),
                        ] {
                            for rect in rects {
                                let origin = page_origin + point(p(rect.x), p(rect.y));
                                let extent = size(p(rect.w), p(rect.h));
                                w.paint_quad(fill(Bounds::new(origin, extent), rgba(color)));
                            }
                        }
                        #[cfg(feature = "ui-test")]
                        if let Some((revision, started)) = trace {
                            eprintln!(
                                "selection_paint={revision} elapsed_us={}",
                                started.elapsed().as_micros()
                            );
                        }
                    },
                )
                .absolute()
                .left_0()
                .top_0()
                .size_full(),
            );
        }
        layer
    }

    fn pages(&self, v: &Layout, cx: &Context<Self>) -> impl IntoElement + use<> {
        let reader = cx.weak_entity();
        div()
            .absolute()
            .inset_0()
            .children(v.visible().map(|i| self.page(v, i)))
            .context_menu(move |menu, w, cx| {
                let Some(entity) = reader.upgrade() else {
                    return menu;
                };
                let s = entity.read(cx);
                let Some(v) = &s.view else { return menu };
                let pos = w.mouse_position();
                let x = num(pos.x) - s.left();
                let y = num(pos.y) - s.top();
                if w.modifiers().control
                    || s.gesture.is_some()
                    || s.scroll_target(v, x, y).is_some()
                {
                    return menu;
                }
                let Some(hit) = v.hit(x, y, s.dpi, false) else {
                    return menu;
                };
                let page = hit.spec.page;
                let item = |label: &'static str, action| {
                    let reader = reader.clone();
                    PopupMenuItem::new(label).on_click(move |_, w, cx| {
                        let _ =
                            reader.update(cx, |s, cx| s.command_at(action, Some((x, y)), w, cx));
                    })
                };
                menu.accessibility_label("PDF 页面菜单")
                    .min_w(p(166.))
                    .when(
                        !s.selection.text.is_empty() || s.selection_pending(),
                        |menu| {
                            menu.item(item("复制", Action::Copy).icon(icon("copy", 16.)))
                                .separator()
                        },
                    )
                    .item(
                        item("放大", Action::ZoomIn)
                            .icon(icon("plus", 16.))
                            .disabled(!v.can_zoom_in(page)),
                    )
                    .item(
                        item("缩小", Action::ZoomOut)
                            .icon(icon("minus", 16.))
                            .disabled(!v.can_zoom_out(page)),
                    )
                    .separator()
                    .item(item("适应页面高度", Action::FitHeight).checked(v.zoom == Zoom::Height))
                    .item(item("适应页面宽度", Action::FitWidth).checked(v.zoom == Zoom::Width))
            })
            .occlude(true)
    }

    pub(super) fn canvas(
        &self,
        v: &Layout,
        cursor: CursorStyle,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let colors = palette(cx);
        #[cfg(feature = "ui-test")]
        if std::env::var_os("LEXORA_TEST_CURSOR").is_some() {
            let pos = w.mouse_position();
            eprintln!(
                "paper_cursor={cursor:?} at={:.0},{:.0} scroll_y={:.0}",
                num(pos.x),
                num(pos.y),
                v.y
            );
        }
        let paper = div()
            .relative()
            .overflow_hidden()
            .w(p(v.width))
            .h_full()
            .bg(colors.canvas)
            .cursor(cursor)
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if s.gesture.is_none() && s.paper_cursor(e.position) != cursor {
                    cx.notify();
                }
            }))
            .child(self.pages(v, cx))
            .children(self.scrollbar(v, ScrollTarget::Horizontal, &colors))
            .children(self.scrollbar(v, ScrollTarget::Vertical, &colors))
            .children(self.translation_overlay(v, w, cx));
        row()
            .relative()
            .w_full()
            .h(p(v.height))
            .overflow_hidden()
            .rounded(p(9.))
            .when(self.sidebar, |d| d.child(self.directory_panel(v, cx)))
            .child(paper)
            .when(self.sidebar, |d| d.child(self.directory_divider(cx)))
            .on_scroll(cx.listener(Self::scroll))
            .on_pinch(cx.listener(|s, e: &PinchEvent, _, cx| {
                let x = num(e.position.x) - s.left();
                let y = num(e.position.y) - s.top();
                if let Some(v) = &mut s.view {
                    v.zoom_by(1. + e.delta as f64, x, y);
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::up))
    }
}
