#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod reader;
#[cfg(windows)]
mod updater;
use gpui_kit::{component::TitleBar, *};
use reader::Reader;
use std::borrow::Cow;

const APP_NAME: &str = env!("CARGO_BIN_NAME");

assets::icon_assets!(
    ReaderIcons,
    [
        LayoutGrid,
        ListTree,
        Bookmark,
        FileClock,
        Printer,
        Trash,
        RotateCcw,
        CaseSensitive,
        WholeWord,
        Languages,
        ResizeCorner,
        SlidersHorizontal,
        Monitor,
        Sun,
        Moon,
        RefreshCw,
        ArrowUpRight,
        Settings
    ]
);
struct ReaderAssets;

impl AssetSource for ReaderAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match ReaderIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = assets::Assets.list(path)?;
        paths.extend(ReaderIcons.list(path)?);
        Ok(paths)
    }
}

fn main() {
    #[cfg(windows)]
    updater::finish_restart();
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let provider = reader_ai::ChatCompletions::default();
    let (commands, updates, background) = reader_app::start(reader_pdf::run, provider);
    let (history, storage) = reader_app::history::History::start(reader_store::open);
    let preferences = reader_app::settings::Preferences::new(history.clone(), reader_ai::Vault);
    // Read on the storage thread while GPUI starts, before painting the first frame.
    let theme = preferences.load_theme();
    gpui_kit::application()
        .with_assets(ReaderAssets)
        .run(move |cx| {
            cx.set_app_identity(APP_NAME, APP_NAME);
            gpui_kit::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let mut size = size(px(1140.), px(800.));
            if let Some(display) = cx.primary_display() {
                let screen = display.bounds().size;
                size.width = size.width.min(screen.width * 0.94);
                size.height = size.height.min(screen.height * 0.90);
            }
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    ..TitleBar::title_bar_options()
                }),
                window_bounds: Some(WindowBounds::centered(None, size, cx)),
                window_min_size: Some(gpui_kit::size(px(650.), px(430.))),
                ..TitleBar::window_options()
            };
            cx.spawn(async move |cx| {
                let theme = theme.await;
                let pending = cx.update(|cx| {
                    gpui_kit::open_window(options, cx, move |window, cx| {
                        cx.new(|cx| {
                            Reader::new(
                                path,
                                (commands, updates),
                                history,
                                preferences,
                                theme,
                                window,
                                cx,
                            )
                        })
                    })
                });
                if let Err(err) = pending.await {
                    eprintln!("无法创建窗口 {err:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    let _ = background.join();
    let _ = storage.join();
}
