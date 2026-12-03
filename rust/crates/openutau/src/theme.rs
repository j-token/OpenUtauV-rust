//! Colors, brushes and track colors of `OpenUtau/Colors` and `ThemeManager.cs`.

use gpui::{rgb, rgba, Hsla, Rgba};

/// The `<Color>` resources of LightTheme.axaml / DarkTheme.axaml / CustomTheme.axaml.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub is_dark_mode: bool,
    pub background: Rgba,
    pub background_pointer_over: Rgba,
    pub background_pressed: Rgba,
    pub background_disabled: Rgba,
    pub foreground: Rgba,
    pub foreground_pointer_over: Rgba,
    pub foreground_pressed: Rgba,
    pub foreground_disabled: Rgba,
    pub border: Rgba,
    pub border_pointer_over: Rgba,
    pub system_accent: Rgba,
    pub system_accent_light1: Rgba,
    pub system_accent_dark1: Rgba,
    pub neutral_accent: Rgba,
    pub neutral_accent_pointer_over: Rgba,
    pub accent1: Rgba,
    pub accent2: Rgba,
    pub accent3: Rgba,
    pub tick_line: Rgba,
    pub bar_number: Rgba,
    pub final_pitch: Rgba,
    pub track_background_alt: Rgba,
    pub warning: Rgba,
    /// Left and right stops of the piano keyboard's gradient brushes, and the key name colors.
    pub white_key: (Rgba, Rgba),
    pub white_key_name: Rgba,
    pub center_key: (Rgba, Rgba),
    pub center_key_name: Rgba,
    pub black_key: (Rgba, Rgba),
    pub black_key_name: Rgba,
}

const TRANSPARENT: Rgba = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

impl Palette {
    pub fn light() -> Self {
        Palette {
            is_dark_mode: false,
            background: rgb(0xFFFFFF),
            background_pointer_over: rgb(0xF0F0F0),
            background_pressed: rgb(0xE0E0E0),
            background_disabled: rgb(0xD0D0D0),
            foreground: rgb(0x000000),
            foreground_pointer_over: rgb(0x000000),
            foreground_pressed: rgb(0x202020),
            foreground_disabled: rgb(0x808080),
            border: rgb(0x707070),
            border_pointer_over: rgb(0xB0B0B0),
            system_accent: rgb(0x4EA6EA),
            system_accent_light1: rgb(0x90CAF9),
            system_accent_dark1: rgb(0x1E88E5),
            neutral_accent: rgb(0xADA1B3),
            neutral_accent_pointer_over: rgb(0x948A99),
            accent1: rgb(0x4EA6EA),
            accent2: rgb(0xFF679D),
            accent3: rgb(0xE62E6E),
            tick_line: rgb(0xAFA3B5),
            bar_number: rgb(0xAFA3B5),
            final_pitch: rgb(0xC0C0C0),
            track_background_alt: rgb(0xF0F0F0),
            warning: rgb(0xFFF4CE),
            white_key: (TRANSPARENT, TRANSPARENT),
            white_key_name: rgb(0xFF347C),
            center_key: (rgb(0xFFDDE6), rgb(0xFFCEDC)),
            center_key_name: rgb(0xFF347C),
            black_key: (rgb(0xFF71A3), rgb(0xFF347C)),
            black_key_name: rgb(0xFFFFFF),
        }
    }

    pub fn dark() -> Self {
        Palette {
            is_dark_mode: true,
            background: rgb(0x303030),
            background_pointer_over: rgb(0x505050),
            background_pressed: rgb(0x707070),
            background_disabled: rgb(0x404040),
            foreground: rgb(0xE0E0E0),
            foreground_pointer_over: rgb(0xFCFCFC),
            foreground_pressed: rgb(0xFFFFFF),
            foreground_disabled: rgb(0xA0A0A0),
            border: rgb(0x707070),
            border_pointer_over: rgb(0xB0B0B0),
            system_accent: rgb(0x4EA6EA),
            system_accent_light1: rgb(0x90CAF9),
            system_accent_dark1: rgb(0x1E88E5),
            neutral_accent: rgb(0x808080),
            neutral_accent_pointer_over: rgb(0xA0A0A0),
            accent1: rgb(0x4EA6EA),
            accent2: rgb(0xFF679D),
            accent3: rgb(0xE62E6E),
            tick_line: rgb(0x707070),
            bar_number: rgb(0xD0D0D0),
            final_pitch: rgb(0xD0D0D0),
            track_background_alt: rgb(0x404040),
            warning: rgb(0x433519),
            white_key: (rgb(0xCC2A63), rgb(0xFF347C)),
            white_key_name: rgb(0xFFFFFF),
            center_key: (rgb(0xCCA5B0), rgb(0xFFCEDC)),
            center_key_name: rgb(0xFF347C),
            black_key: (TRANSPARENT, TRANSPARENT),
            black_key_name: rgb(0xFFFFFF),
        }
    }

    /// DarkNewTheme.axaml, the original OpenUtau's dark palette.
    pub fn dark_new() -> Self {
        Palette {
            is_dark_mode: true,
            background: rgb(0x26232C),
            background_pointer_over: rgb(0x36313F),
            background_pressed: rgb(0x484255),
            background_disabled: rgb(0x2C2933),
            foreground: rgb(0xCDCAD4),
            foreground_pointer_over: rgb(0xE9E6F0),
            foreground_pressed: rgb(0xFFFFFF),
            foreground_disabled: rgb(0x7E778C),
            border: rgb(0x544E60),
            border_pointer_over: rgb(0x878096),
            system_accent: rgb(0x4EA6EA),
            system_accent_light1: rgb(0x90CAF9),
            system_accent_dark1: rgb(0x1E88E5),
            neutral_accent: rgb(0x878096),
            neutral_accent_pointer_over: rgb(0xB0ABBC),
            accent1: rgb(0x4EA6EA),
            accent2: rgb(0xFF679D),
            accent3: rgb(0xE62E6E),
            tick_line: rgb(0x615B73),
            bar_number: rgb(0xB0ABBC),
            final_pitch: rgb(0xC0BACD),
            track_background_alt: rgb(0x302C38),
            warning: rgb(0x433519),
            white_key: (rgb(0xCC527C), rgb(0xFF4D8B)),
            white_key_name: rgb(0xFFFFFF),
            center_key: (rgb(0xCCA5B0), rgb(0xFFCEDC)),
            center_key_name: rgb(0xFF4D8B),
            black_key: (TRANSPARENT, TRANSPARENT),
            black_key_name: rgb(0xCDCAD4),
        }
    }

    /// The colors of a theme file in its key order, from `BackgroundColor` to `BlackKeyNameColor`.
    /// A theme without `WarningColor` paints no warning, as at start-up before any theme set one.
    fn from_hex(is_dark_mode: bool, c: [u32; 31], warning: Option<u32>) -> Self {
        Palette {
            is_dark_mode,
            background: rgb(c[0]),
            background_pointer_over: rgb(c[1]),
            background_pressed: rgb(c[2]),
            background_disabled: rgb(c[3]),
            foreground: rgb(c[4]),
            foreground_pointer_over: rgb(c[5]),
            foreground_pressed: rgb(c[6]),
            foreground_disabled: rgb(c[7]),
            border: rgb(c[8]),
            border_pointer_over: rgb(c[9]),
            system_accent: rgb(c[10]),
            system_accent_light1: rgb(c[11]),
            system_accent_dark1: rgb(c[12]),
            neutral_accent: rgb(c[13]),
            neutral_accent_pointer_over: rgb(c[14]),
            accent1: rgb(c[15]),
            accent2: rgb(c[16]),
            accent3: rgb(c[17]),
            tick_line: rgb(c[18]),
            bar_number: rgb(c[19]),
            final_pitch: rgb(c[20]),
            track_background_alt: rgb(c[21]),
            warning: warning.map_or(TRANSPARENT, rgb),
            white_key: (rgb(c[22]), rgb(c[23])),
            white_key_name: rgb(c[24]),
            center_key: (rgb(c[25]), rgb(c[26])),
            center_key_name: rgb(c[27]),
            black_key: (rgb(c[28]), rgb(c[29])),
            black_key_name: rgb(c[30]),
        }
    }

    /// GraphiteTheme.axaml.
    pub fn graphite() -> Self {
        Palette::from_hex(
            true,
            [
                0x17191C, 0x25282D, 0x30343A, 0x202226, 0xF5F7FA, 0xFFFFFF, 0xD9DEE5, 0x858C96, 0x464C54, 0xAAB2BC,
                0xD9DEE5, 0xFFFFFF, 0x8D96A1, 0x858C96, 0xC5CBD3, 0x4A535E, 0x71818D, 0x8FA8BC, 0x30353B, 0xF5F7FA,
                0xB7D0DF, 0x202328, 0xF8FAFC, 0xDDE2E8, 0x15171A, 0xB9C1CB, 0x8C96A2, 0x15171A, 0x30353B, 0x17191C,
                0xFFFFFF,
            ],
            None,
        )
    }

    /// IceTheme.axaml.
    pub fn ice() -> Self {
        Palette::from_hex(
            true,
            [
                0x10181D, 0x19272E, 0x243740, 0x172126, 0xEAF7FA, 0xFFFFFF, 0xC7E4EA, 0x78919A, 0x35515B, 0x8CC5D2,
                0x8CC5D2, 0xD8F6FA, 0x397181, 0x6F8992, 0xB5D2D9, 0x245566, 0x3D91A8, 0x72B8C9, 0x263A42, 0xEAF7FA,
                0x9BD3E1, 0x17242A, 0xF4FBFC, 0xD0E5E9, 0x102027, 0xAFC9CF, 0x7899A2, 0x102027, 0x29434C, 0x142329,
                0xF4FBFC,
            ],
            None,
        )
    }

    /// SilverTheme.axaml.
    pub fn silver() -> Self {
        Palette::from_hex(
            false,
            [
                0xEEF0F2, 0xE1E5E8, 0xD3D9DE, 0xE6E8EA, 0x1D2227, 0x0C1115, 0x303840, 0x7B858D, 0xAEB7BF, 0x66727C,
                0x596873, 0x8796A2, 0x35424C, 0x98A2AA, 0x68747D, 0x74828C, 0x26323B, 0xA9B8C1, 0xCBD1D5, 0x20272D,
                0x4D7890, 0xE3E7EA, 0xFFFFFF, 0xE4E8EB, 0x1B2228, 0xC7CED3, 0xA8B2B9, 0x1B2228, 0x4C5861, 0x273139,
                0xFFFFFF,
            ],
            None,
        )
    }

    /// LightBreezeTheme.axaml.
    pub fn light_breeze() -> Self {
        Palette::from_hex(
            false,
            [
                0xF6F8F5, 0xEEF3EB, 0xE1E8DD, 0xD4DBD0, 0x293026, 0x1F261D, 0x20271D, 0x7D8678, 0xC4CCC0, 0xA8B39F,
                0x78AD35, 0xA7D76A, 0x5E8729, 0x9EA89A, 0x899682, 0x78AD35, 0xA7D76A, 0xDDE7D3, 0xD7DED3, 0x68715F,
                0x7E8877, 0xEDF2EA, 0xF8FBF6, 0xF8FBF6, 0x5C6B52, 0xDCE7D4, 0xD1E0C8, 0x40632A, 0xA8BE95, 0x95AF7F,
                0xFFFFFF,
            ],
            Some(0xFFF4CE),
        )
    }

    /// NeapolitanTheme.axaml.
    pub fn neapolitan() -> Self {
        Palette::from_hex(
            false,
            [
                0xFFF8F3, 0xFFF1E8, 0xF3E0D6, 0xE9DDD6, 0x5B463D, 0x4A372F, 0x3E2E27, 0xA89386, 0xD8BEB2, 0xC8A89A,
                0xC98A7A, 0xDEAA9D, 0xA56C5F, 0xBFA79C, 0xA89084, 0xC98A7A, 0xE5B6AB, 0x8D6659, 0xE8D8CF, 0x9A7B6F,
                0xC98F7E, 0xFDF0E6, 0xFFF7EE, 0xFFF7EE, 0x8F786D, 0xEFD3C4, 0xE8C4B5, 0x7F6256, 0xD5A7A4, 0xC88E90,
                0xFFFDF9,
            ],
            Some(0xFFF4CE),
        )
    }

    /// SynthVTheme.axaml.
    pub fn synth_v() -> Self {
        let palette = Palette::from_hex(
            true,
            [
                0x262626, 0x262626, 0x3E3E3E, 0x2B2B2B, 0xB4B4B4, 0xDADADA, 0x535353, 0x7F7F7F, 0x3C3C3C, 0x606060,
                0x78AD35, 0xB0E56D, 0x567D26, 0x909090, 0xB0B0B0, 0x78AD35, 0xB0E56D, 0xCFCFCF, 0x1D1D1D, 0xC8C8C8,
                0x646464, 0x2E2E2E, 0x555555, 0x555555, 0xFFFFFF, 0xB4B4B4, 0xB4B4B4, 0xFFFFFF, 0x232323, 0x232323,
                0xFFFFFF,
            ],
            None,
        );
        Palette { accent3: rgba(0xCFCFCFCC), ..palette }
    }

    /// TealTheme.axaml.
    pub fn teal() -> Self {
        Palette::from_hex(
            true,
            [
                0x1E2326, 0x242B2F, 0x303A40, 0x262E33, 0xC1CAD0, 0xDEE6EB, 0x9EA9B1, 0x7A848C, 0x3A454D, 0x52606A,
                0x5FAE8B, 0x88CCAE, 0x478167, 0x8C989F, 0xA4B0B8, 0x5FAE8B, 0x88CCAE, 0xC5D2DA, 0x171D21, 0xB2BEC6,
                0x68737B, 0x2A3339, 0x4E5961, 0x4E5961, 0xF3F6F8, 0x90A4AF, 0x90A4AF, 0xFFFFFF, 0x1A1F22, 0x1A1F22,
                0xFFFFFF,
            ],
            Some(0x433519),
        )
    }

    /// The built-in theme a name picks in `App.SetTheme`, with the names earlier versions saved.
    pub fn built_in(name: &str) -> Option<Self> {
        Some(match name {
            "Light" | "Daylight" => Palette::light(),
            "Dark" => Palette::dark(),
            "Dark_New" | "Midnight" => Palette::dark_new(),
            "SynthV" => Palette::synth_v(),
            "Neapolitan" => Palette::neapolitan(),
            "Dark Teal" => Palette::teal(),
            "Light Breeze" => Palette::light_breeze(),
            "Graphite" => Palette::graphite(),
            "Ice" => Palette::ice(),
            "Silver" => Palette::silver(),
            _ => return None,
        })
    }

    /// CustomTheme.axaml before a custom theme file is applied. It has no `WarningColor`, so the
    /// `WarningBrush` that binds it paints nothing.
    pub fn custom_defaults() -> Self {
        Palette { border: rgb(0x707070), warning: Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }, ..Palette::light() }
    }

    /// `App.SetTheme`. While the theme editor is open its colors apply instead, as it writes
    /// them straight into the app's resources.
    pub fn for_theme_name(name: &str) -> Self {
        if let Some(edited) = *EDITED_PALETTE.lock() {
            return edited;
        }
        Palette::built_in(name).unwrap_or_else(|| {
            crate::custom_theme::load(name).map_or_else(Palette::custom_defaults, |yaml| yaml.palette())
        })
    }
}

/// `ThemeManager.builtInThemes`, in the order the theme box lists them.
pub const BUILT_IN_THEMES: [&str; 10] =
    ["Light", "Dark", "Dark_New", "SynthV", "Light Breeze", "Neapolitan", "Dark Teal", "Graphite", "Ice", "Silver"];

/// `ThemeManager.IsBuiltInTheme`.
pub fn is_built_in_theme(name: &str) -> bool {
    BUILT_IN_THEMES.contains(&name)
}

static EDITED_PALETTE: parking_lot::Mutex<Option<Palette>> = parking_lot::Mutex::new(None);

/// The theme editor's colors, or `None` once it closes.
pub fn set_edited_palette(palette: Option<Palette>) {
    *EDITED_PALETTE.lock() = palette;
}

/// `ButtonCornerRadius` of `App.SetUiCornerRadii`: buttons and toggle buttons.
pub fn button_corner_radius() -> f32 {
    openutau_core::util::preferences::get().button_corner_radius.clamp(0.0, 10.0) as f32
}

/// `UiCornerRadius` of `App.SetUiCornerRadii`: text boxes and combo boxes.
pub fn ui_corner_radius() -> f32 {
    openutau_core::util::preferences::get().ui_corner_radius.clamp(0.0, 10.0) as f32
}

pub fn with_opacity(color: Rgba, opacity: f32) -> Rgba {
    Rgba { a: color.a * opacity, ..color }
}

/// The brushes of Brushes.axaml that the main window uses, resolved for one palette.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub palette: Palette,
    pub is_dark_mode: bool,
    /// SystemControlBackgroundAltHighBrush / SystemRegionBrush / MenuFlyoutPresenterBackground.
    pub background: Rgba,
    pub background_semi: Rgba,
    pub background_pointer_over: Rgba,
    /// SystemControlForegroundBaseHighBrush.
    pub foreground: Rgba,
    pub foreground_secondary: Rgba,
    pub foreground_disabled: Rgba,
    pub menu_border: Rgba,
    /// SystemControlHighlightBaseMediumHighBrush, used by menu separators.
    pub separator: Rgba,
    pub tick_line: Rgba,
    pub tick_line_low: Rgba,
    pub bar_number: Rgba,
    pub track_background_alt: Rgba,
    pub neutral_accent: Rgba,
    pub neutral_accent_semi: Rgba,
    pub neutral_accent_semi2: Rgba,
    pub neutral_accent_pointer_over: Rgba,
    pub accent1: Rgba,
    pub accent1_semi: Rgba,
    pub accent2: Rgba,
    pub accent2_semi: Rgba,
    pub system_accent: Rgba,
    /// ButtonBackgroundPointerOver: ForegroundColorPressed at 0.25.
    pub button_background_pointer_over: Rgba,
    /// Fluent ButtonBackground (SystemControlBackgroundBaseLowBrush).
    pub button_background: Rgba,
    pub warning_icon: Rgba,
}

impl Theme {
    pub fn new(palette: Palette) -> Self {
        Theme {
            palette,
            is_dark_mode: palette.is_dark_mode,
            background: palette.background,
            background_semi: with_opacity(palette.background, 0.5),
            background_pointer_over: palette.background_pointer_over,
            foreground: palette.foreground,
            foreground_secondary: with_opacity(palette.foreground, 0.65),
            foreground_disabled: palette.foreground_disabled,
            menu_border: palette.border,
            separator: palette.border_pointer_over,
            tick_line: palette.tick_line,
            tick_line_low: with_opacity(palette.tick_line, 0.5),
            bar_number: palette.bar_number,
            track_background_alt: palette.track_background_alt,
            neutral_accent: palette.neutral_accent,
            neutral_accent_semi: with_opacity(palette.neutral_accent, 0.5),
            neutral_accent_semi2: with_opacity(palette.neutral_accent, 0.25),
            neutral_accent_pointer_over: palette.neutral_accent_pointer_over,
            accent1: palette.accent1,
            accent1_semi: with_opacity(palette.accent1, 0.5),
            accent2: palette.accent2,
            accent2_semi: with_opacity(palette.accent2, 0.5),
            system_accent: palette.system_accent,
            button_background_pointer_over: with_opacity(palette.foreground_pressed, 0.25),
            button_background: palette.background_pointer_over,
            warning_icon: rgb(0xE8A317),
        }
    }

    pub fn for_theme_name(name: &str) -> Self {
        Theme::new(Palette::for_theme_name(name))
    }
}

/// `ThemeManager.TrackColors`.
#[derive(Clone, Copy, Debug)]
pub struct TrackColor {
    pub name: &'static str,
    pub accent: Rgba,
    pub accent_dark: Rgba,
    pub accent_light: Rgba,
    pub accent_center_key: Rgba,
}

impl TrackColor {
    pub fn accent_light_semi(&self) -> Rgba {
        with_opacity(self.accent_light, 0.5)
    }
}

const fn track_color(name: &'static str, accent: u32, dark: u32, light: u32, center_key: u32) -> TrackColor {
    TrackColor {
        name,
        accent: hex(accent),
        accent_dark: hex(dark),
        accent_light: hex(light),
        accent_center_key: hex(center_key),
    }
}

const fn hex(value: u32) -> Rgba {
    Rgba {
        r: ((value >> 16) & 0xFF) as f32 / 255.0,
        g: ((value >> 8) & 0xFF) as f32 / 255.0,
        b: (value & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

pub static TRACK_COLORS: [TrackColor; 29] = [
    track_color("Pink", 0xF06292, 0xEC407A, 0xF48FB1, 0xFAC7D8),
    track_color("Red", 0xEF5350, 0xE53935, 0xE57373, 0xF2B9B9),
    track_color("Orange", 0xFF8A65, 0xFF7043, 0xFFAB91, 0xFFD5C8),
    track_color("Yellow", 0xFBC02D, 0xF9A825, 0xFDD835, 0xFEF1B6),
    track_color("Light Green", 0xCDDC39, 0xC0CA33, 0xDCE775, 0xF2F7CE),
    track_color("Green", 0x66BB6A, 0x43A047, 0xA5D6A7, 0xD2EBD3),
    track_color("Light Blue", 0x4FC3F7, 0x29B6F6, 0x81D4FA, 0xC0EAFD),
    track_color("Blue", 0x4EA6EA, 0x1E88E5, 0x90CAF9, 0xC8E5FC),
    track_color("Purple", 0xBA68C8, 0xAB47BC, 0xCE93D8, 0xE7C9EC),
    track_color("Pink2", 0xE91E63, 0xC2185B, 0xF06292, 0xF8B1C9),
    track_color("Red2", 0xD32F2F, 0xB71C1C, 0xEF5350, 0xF7A9A8),
    track_color("Orange2", 0xFF5722, 0xE64A19, 0xFF7043, 0xFFB8A1),
    track_color("Yellow2", 0xFF8F00, 0xFF7F00, 0xFFB300, 0xFFE097),
    track_color("Light Green2", 0xAFB42B, 0x9E9D24, 0xCDDC39, 0xE6EE9C),
    track_color("Green2", 0x2E7D32, 0x1B5E20, 0x43A047, 0xA1D0A3),
    track_color("Light Blue2", 0x1976D2, 0x0D47A1, 0x2196F3, 0x90CBF9),
    track_color("Blue2", 0x3949AB, 0x283593, 0x5C6BC0, 0xAEB5E0),
    track_color("Purple2", 0x7B1FA2, 0x4A148C, 0xAB47BC, 0xD5A3DE),
    track_color("Cyan", 0x26C6DA, 0x00ACC1, 0x80DEEA, 0xB2EBF2),
    track_color("Teal", 0x26A69A, 0x00897B, 0x80CBC4, 0xB2DFDB),
    track_color("Rose", 0xF06292, 0xC34278, 0xF8BBD0, 0xFCE4EC),
    track_color("Amber", 0xFFC107, 0xE8950B, 0xFFD54F, 0xFFE082),
    track_color("Mint", 0x80CBC4, 0x42A79D, 0xB2DFDB, 0xE0F2F1),
    track_color("Indigo", 0x5C6BC0, 0x3643A6, 0x9FA8DA, 0xC5CAE9),
    track_color("Deep Purple", 0x7E57C2, 0x5E35B1, 0xB39DDB, 0xD1C4E9),
    track_color("Brown", 0x8D6E63, 0x6D4C41, 0xBCAAA4, 0xD7CCC8),
    track_color("Blue Grey", 0x78909C, 0x546E7A, 0xB0BEC5, 0xCFD8DC),
    track_color("Lime", 0x9CCC65, 0x7CB342, 0xC5E1A5, 0xDCEDC8),
    track_color("Deep Orange", 0xFF7043, 0xF4511E, 0xFFAB91, 0xFFCCBC),
];

/// `ThemeManager.GetTrackColor`: unknown names are Blue.
pub fn track_color_by_name(name: &str) -> &'static TrackColor {
    TRACK_COLORS
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| TRACK_COLORS.iter().find(|c| c.name == "Blue").unwrap())
}

pub fn white() -> Rgba {
    rgb(0xFFFFFF)
}

pub fn argb(a: u8, r: u8, g: u8, b: u8) -> Rgba {
    rgba(((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | a as u32)
}

pub fn hsla(color: Rgba) -> Hsla {
    color.into()
}

/// `ui.fontfamily` of Strings.axaml, with the language overrides of ja-JP, zh-CN and th-TH.
pub fn ui_font_family(strings: &crate::i18n::Strings) -> &'static str {
    let families = strings.try_get("ui.fontfamily").unwrap_or("Segoe UI");
    let installed = ["Meiryo UI", "Microsoft YaHei UI", "Segoe UI"];
    families
        .split(',')
        .map(str::trim)
        .find(|f| installed.contains(f))
        .unwrap_or("Segoe UI")
}

/// The original shapes with HarfBuzz, which kerns. gpui gives DirectWrite an empty typography
/// for a font that names no features, and DirectWrite then lays the glyphs out unkerned.
pub fn font_features() -> gpui::FontFeatures {
    gpui::FontFeatures(std::sync::Arc::new(vec![("kern".into(), 1)]))
}

pub fn kerned_font(family: impl Into<gpui::SharedString>) -> gpui::Font {
    gpui::Font { features: font_features(), ..gpui::font(family) }
}

pub trait UiFont: gpui::Styled + Sized {
    /// `font_family`, kerned as the original is, for this element and the text inside it.
    fn ui_font(mut self, family: impl Into<gpui::SharedString>) -> Self {
        let text = self.text_style().get_or_insert_with(Default::default);
        text.font_family = Some(family.into());
        text.font_features = Some(font_features());
        self
    }
}

impl<T: gpui::Styled> UiFont for T {}

pub mod font_size {
    /// Styles.axaml: TextBlock, Button, MenuItem, ComboBox.
    pub const UI: f32 = 12.0;
    /// Border.playback TextBlock.
    pub const PLAYBACK: f32 = 11.0;
    /// TickBackground bar numbers, tempos and time signatures.
    pub const TICK: f32 = 10.0;
    /// Track header volume and pan values.
    pub const FADER_VALUE: f32 = 9.0;
}

/// Segoe UI ascent + descent over its em size: the line box height Avalonia gives a
/// single text line, so text sits where it does in the original.
pub const LINE_HEIGHT_RATIO: f32 = (2210.0 + 514.0) / 2048.0;
pub const ASCENT_RATIO: f32 = 2210.0 / 2048.0;

pub fn line_height(font_size: f32) -> f32 {
    font_size * LINE_HEIGHT_RATIO
}
