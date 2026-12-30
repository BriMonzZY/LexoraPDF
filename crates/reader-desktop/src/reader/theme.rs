use gpui_kit::{
    App, Rgba, Window, WindowAppearance,
    component::{ActiveTheme, Theme, ThemeMode},
    rgb, rgba,
};
use reader_app::settings::ThemePreference;

fn mode(preference: ThemePreference, system: WindowAppearance) -> ThemeMode {
    match preference {
        ThemePreference::System => system.into(),
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark => ThemeMode::Dark,
    }
}

pub(super) fn apply(preference: ThemePreference, w: &mut Window, cx: &mut App) {
    let mode = mode(preference, w.appearance());
    if cx.theme().mode != mode {
        Theme::change(mode, Some(w), cx);
        if mode.is_dark() {
            Theme::update(cx, |theme| {
                theme.colors.input = rgb(0x4b5c71).into();
                theme.colors.ring = rgb(0x89c5ff).into();
            });
        }
    }
}

/// Reader chrome follows the same mode as GPUI's inputs, menus and tooltips.
/// The PDF and thumbnail rasters always keep their original page colours.
#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub window: Rgba,
    pub surface: Rgba,
    pub panel: Rgba,
    pub canvas: Rgba,
    pub inset: Rgba,
    pub ink: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub accent: Rgba,
    pub selected: Rgba,
    pub selected_border: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    pub primary: Rgba,
    pub primary_hover: Rgba,
    pub primary_pressed: Rgba,
    pub translate_on: Rgba,
    pub success: Rgba,
    pub danger: Rgba,
    pub danger_hover: Rgba,
    pub backdrop: Rgba,
}

pub(super) fn palette(cx: &App) -> Palette {
    let dark = cx.theme().is_dark();
    let color = |day, night| rgb(if dark { night } else { day });
    Palette {
        window: color(0xeff5fa, 0x161c25),
        surface: color(0xffffff, 0x232c38),
        panel: color(0xf9fbfd, 0x1d2530),
        canvas: color(0xe2e9f0, 0x10151c),
        inset: color(0xeaf0f6, 0x131a23),
        ink: color(0x172b43, 0xe8eef7),
        muted: color(0x576b83, 0xadbed2),
        line: color(0xd6e0ea, 0x394759),
        accent: color(0x086cce, 0x89c5ff),
        selected: color(0xe0efff, 0x203e5c),
        selected_border: color(0xb6d5f9, 0x406990),
        hover: color(0xeaf2fa, 0x303e50),
        pressed: color(0xd2e6fd, 0x354d68),
        primary: color(0x086cce, 0x196dc1),
        primary_hover: color(0x075ab2, 0x2079ce),
        primary_pressed: color(0x06478b, 0x155493),
        translate_on: color(0x0b4b96, 0x155eaa),
        success: color(0x007858, 0x66d5ad),
        danger: color(0xb4353d, 0xff989d),
        danger_hover: color(0xffeeee, 0x523037),
        backdrop: rgba(if dark { 0x02060cb0 } else { 0x142e4b58 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_system_preference_follows_appearance_changes() {
        for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
            assert_eq!(
                mode(ThemePreference::System, appearance),
                ThemeMode::from(appearance)
            );
            assert_eq!(mode(ThemePreference::Light, appearance), ThemeMode::Light);
            assert_eq!(mode(ThemePreference::Dark, appearance), ThemeMode::Dark);
        }
    }
}
