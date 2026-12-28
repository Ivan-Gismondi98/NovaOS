//! Generato da `scripts/design/genera_tema.py`: non modificare a mano.

/// Misure, caratteri e movimento comuni ai temi. Le lunghezze sono in pixel logici.
pub mod base {
    use crate::{Color, CubicBezier, Milliseconds, TextStyle};
    pub const SPACE_1: f32 = 4.0;
    pub const SPACE_2: f32 = 8.0;
    pub const SPACE_3: f32 = 12.0;
    pub const SPACE_4: f32 = 16.0;
    pub const SPACE_5: f32 = 20.0;
    pub const SPACE_6: f32 = 24.0;
    pub const SPACE_8: f32 = 32.0;
    pub const RADIUS_SM: f32 = 6.0;
    pub const RADIUS_MD: f32 = 8.0;
    pub const RADIUS_LG: f32 = 12.0;
    pub const RADIUS_XL: f32 = 14.0;
    pub const RADIUS_FULL: f32 = 9999.0;
    pub const SIZE_TOPBAR: f32 = 40.0;
    pub const SIZE_TITLEBAR: f32 = 38.0;
    pub const SIZE_NAV_ITEM: f32 = 30.0;
    pub const SIZE_NAV_ITEM_LARGE: f32 = 34.0;
    pub const SIZE_SIDEBAR: f32 = 168.0;
    pub const SIZE_DOCK: f32 = 62.0;
    pub const SIZE_DOCK_SIDE: f32 = 96.0;
    pub const SIZE_DOCK_ICON: f32 = 40.0;
    pub const SIZE_DOCK_PITCH: f32 = 60.0;
    pub const SIZE_QUICK_PANEL: f32 = 320.0;
    pub const SIZE_LAUNCHER_WIDTH: f32 = 488.0;
    pub const SIZE_LAUNCHER_HEIGHT: f32 = 424.0;
    pub const SIZE_GRID_PITCH: f32 = 92.0;
    pub const SIZE_FILE_ICON: f32 = 56.0;
    pub const SIZE_SLIDER_TRACK: f32 = 6.0;
    pub const SIZE_SLIDER_KNOB: f32 = 16.0;
    pub const SIZE_CONTROL: f32 = 30.0;
    pub const SIZE_HIT_MIN: f32 = 28.0;
    pub const SIZE_HIT_TOUCH: f32 = 40.0;
    pub const SIZE_FOCUS_RING: f32 = 2.0;
    pub const SIZE_FOCUS_GAP: f32 = 2.0;
    pub const FONT_UI: &[&str] = &["Noto Sans", "sans-serif"];
    pub const FONT_MONO: &[&str] = &["Noto Sans Mono", "monospace"];
    pub const FONT_UI_WIDTH: f32 = 87.5;
    pub const TYPE_CAPTION: TextStyle = TextStyle {
        family: FONT_UI,
        size: 11.0,
        line_height: 15.0,
        weight: 400,
    };
    pub const TYPE_BODY: TextStyle = TextStyle {
        family: FONT_UI,
        size: 13.0,
        line_height: 18.0,
        weight: 400,
    };
    pub const TYPE_LABEL: TextStyle = TextStyle {
        family: FONT_UI,
        size: 13.0,
        line_height: 18.0,
        weight: 500,
    };
    pub const TYPE_HEADING: TextStyle = TextStyle {
        family: FONT_UI,
        size: 15.0,
        line_height: 20.0,
        weight: 600,
    };
    pub const TYPE_TITLE: TextStyle = TextStyle {
        family: FONT_UI,
        size: 20.0,
        line_height: 26.0,
        weight: 600,
    };
    pub const TYPE_DISPLAY: TextStyle = TextStyle {
        family: FONT_UI,
        size: 32.0,
        line_height: 38.0,
        weight: 600,
    };
    pub const MOTION_FAST: Milliseconds = Milliseconds(120);
    pub const MOTION_BASE: Milliseconds = Milliseconds(200);
    pub const MOTION_SLOW: Milliseconds = Milliseconds(280);
    pub const MOTION_REDUCED: Milliseconds = Milliseconds(120);
    pub const MOTION_ENTER: CubicBezier = CubicBezier::new(0.2, 0.0, 0.0, 1.0);
    pub const MOTION_EXIT: CubicBezier = CubicBezier::new(0.4, 0.0, 1.0, 1.0);
    pub const BLUR_WINDOW: f32 = 24.0;
    pub const BLUR_PANEL: f32 = 32.0;
    pub const BLUR_BAR: f32 = 24.0;
    pub const WINDOW_BUTTON_CLOSE_TOP: Color = Color::rgba(255, 150, 146, 255);
    pub const WINDOW_BUTTON_CLOSE_BOTTOM: Color = Color::rgba(227, 61, 71, 255);
    pub const WINDOW_BUTTON_CLOSE_EDGE: Color = Color::rgba(176, 22, 40, 255);
    pub const WINDOW_BUTTON_CLOSE_SYMBOL: Color = Color::rgba(82, 0, 12, 255);
    pub const WINDOW_BUTTON_MINIMIZE_TOP: Color = Color::rgba(255, 222, 120, 255);
    pub const WINDOW_BUTTON_MINIMIZE_BOTTOM: Color = Color::rgba(225, 153, 26, 255);
    pub const WINDOW_BUTTON_MINIMIZE_EDGE: Color = Color::rgba(168, 96, 0, 255);
    pub const WINDOW_BUTTON_MINIMIZE_SYMBOL: Color = Color::rgba(84, 42, 0, 255);
    pub const WINDOW_BUTTON_MAXIMIZE_TOP: Color = Color::rgba(128, 238, 176, 255);
    pub const WINDOW_BUTTON_MAXIMIZE_BOTTOM: Color = Color::rgba(25, 171, 97, 255);
    pub const WINDOW_BUTTON_MAXIMIZE_EDGE: Color = Color::rgba(0, 116, 62, 255);
    pub const WINDOW_BUTTON_MAXIMIZE_SYMBOL: Color = Color::rgba(0, 54, 28, 255);
}

/// Temi ufficiali.
pub mod themes {
    use crate::{
        Color, Colors, DockPlacement, FolderColors, Materials, Mode, QuickTile, RunningIndicator,
        Shadow, Shadows, Theme, ThemeId,
    };

    pub const PURE: Theme = Theme {
        id: ThemeId("pure"),
        name: "NOVA Pure",
        mode: Mode::Light,
        suggested_dock: DockPlacement::Bottom,
        running_indicator: RunningIndicator::Dot,
        quick_tile: QuickTile::TileOutside,
        colors: Colors {
            bar: Color::rgba(201, 217, 251, 255),
            surface: Color::rgba(234, 237, 253, 255),
            titlebar: Color::rgba(234, 237, 253, 255),
            sidebar: Color::rgba(234, 237, 253, 255),
            panel: Color::rgba(234, 237, 253, 255),
            surface_raised: Color::rgba(241, 242, 250, 255),
            field: Color::rgba(238, 239, 248, 255),
            selection: Color::rgba(183, 211, 253, 255),
            text: Color::rgba(11, 19, 48, 255),
            text_secondary: Color::rgba(68, 80, 107, 255),
            link: Color::rgba(11, 75, 192, 255),
            accent: Color::rgba(30, 107, 250, 255),
            accent_on: Color::rgba(255, 255, 255, 255),
            accent_alt: Color::rgba(122, 53, 245, 255),
            control_border: Color::rgba(90, 101, 136, 255),
            border: Color::rgba(249, 248, 255, 255),
            success: Color::rgba(5, 90, 42, 255),
            warning: Color::rgba(116, 67, 0, 255),
            danger: Color::rgba(160, 24, 40, 255),
        },
        folder: FolderColors {
            top: Color::rgba(73, 179, 253, 255),
            bottom: Color::rgba(82, 108, 250, 255),
            tab: Color::rgba(47, 143, 245, 255),
        },
        materials: Materials {
            window: 0.9,
            panel: 0.86,
            bar: 0.86,
            tint: 0.6,
        },
        shadows: Shadows {
            window: Shadow {
                color: Color::rgba(0, 8, 20, 56),
                offset_x: 0.0,
                offset_y: 12.0,
                blur: 32.0,
                spread: 0.0,
            },
            panel: Shadow {
                color: Color::rgba(0, 8, 20, 41),
                offset_x: 0.0,
                offset_y: 8.0,
                blur: 24.0,
                spread: 0.0,
            },
        },
        dock_radius: 24.0,
        glow: 0.0,
        contrast_backdrop: Color::rgba(27, 43, 74, 255),
    };
    pub const COSMIC: Theme = Theme {
        id: ThemeId("cosmic"),
        name: "NOVA Cosmic",
        mode: Mode::Dark,
        suggested_dock: DockPlacement::Side,
        running_indicator: RunningIndicator::Line,
        quick_tile: QuickTile::CircleOutside,
        colors: Colors {
            bar: Color::rgba(0, 11, 26, 255),
            surface: Color::rgba(9, 18, 38, 255),
            titlebar: Color::rgba(42, 35, 56, 255),
            sidebar: Color::rgba(1, 10, 25, 255),
            panel: Color::rgba(4, 16, 31, 255),
            surface_raised: Color::rgba(23, 31, 56, 255),
            field: Color::rgba(21, 30, 51, 255),
            selection: Color::rgba(11, 47, 119, 255),
            text: Color::rgba(243, 247, 255, 255),
            text_secondary: Color::rgba(171, 180, 204, 255),
            link: Color::rgba(92, 168, 255, 255),
            accent: Color::rgba(15, 111, 234, 255),
            accent_on: Color::rgba(255, 255, 255, 255),
            accent_alt: Color::rgba(143, 75, 231, 255),
            control_border: Color::rgba(108, 124, 163, 255),
            border: Color::rgba(95, 105, 142, 255),
            success: Color::rgba(47, 208, 138, 255),
            warning: Color::rgba(255, 196, 92, 255),
            danger: Color::rgba(255, 122, 133, 255),
        },
        folder: FolderColors {
            top: Color::rgba(15, 128, 254, 255),
            bottom: Color::rgba(33, 63, 246, 255),
            tab: Color::rgba(34, 195, 255, 255),
        },
        materials: Materials {
            window: 0.9,
            panel: 0.86,
            bar: 0.9,
            tint: 0.6,
        },
        shadows: Shadows {
            window: Shadow {
                color: Color::rgba(0, 8, 20, 115),
                offset_x: 0.0,
                offset_y: 12.0,
                blur: 32.0,
                spread: 0.0,
            },
            panel: Shadow {
                color: Color::rgba(0, 8, 20, 97),
                offset_x: 0.0,
                offset_y: 8.0,
                blur: 24.0,
                spread: 0.0,
            },
        },
        dock_radius: 31.0,
        glow: 0.55,
        contrast_backdrop: Color::rgba(224, 139, 208, 255),
    };
    pub const DEEP_BLUE: Theme = Theme {
        id: ThemeId("deep-blue"),
        name: "NOVA Deep Blue",
        mode: Mode::Dark,
        suggested_dock: DockPlacement::Bottom,
        running_indicator: RunningIndicator::Dot,
        quick_tile: QuickTile::TileInside,
        colors: Colors {
            bar: Color::rgba(6, 36, 83, 255),
            surface: Color::rgba(7, 27, 55, 255),
            titlebar: Color::rgba(16, 48, 97, 255),
            sidebar: Color::rgba(12, 31, 59, 255),
            panel: Color::rgba(2, 15, 40, 255),
            surface_raised: Color::rgba(21, 38, 74, 255),
            field: Color::rgba(16, 38, 74, 255),
            selection: Color::rgba(12, 63, 126, 255),
            text: Color::rgba(237, 242, 255, 255),
            text_secondary: Color::rgba(169, 183, 211, 255),
            link: Color::rgba(88, 180, 255, 255),
            accent: Color::rgba(15, 111, 234, 255),
            accent_on: Color::rgba(255, 255, 255, 255),
            accent_alt: Color::rgba(23, 169, 250, 255),
            control_border: Color::rgba(122, 143, 184, 255),
            border: Color::rgba(86, 122, 178, 255),
            success: Color::rgba(53, 211, 154, 255),
            warning: Color::rgba(255, 196, 92, 255),
            danger: Color::rgba(255, 141, 150, 255),
        },
        folder: FolderColors {
            top: Color::rgba(30, 155, 250, 255),
            bottom: Color::rgba(1, 112, 233, 255),
            tab: Color::rgba(34, 195, 255, 255),
        },
        materials: Materials {
            window: 0.9,
            panel: 0.9,
            bar: 0.88,
            tint: 0.6,
        },
        shadows: Shadows {
            window: Shadow {
                color: Color::rgba(0, 8, 20, 115),
                offset_x: 0.0,
                offset_y: 12.0,
                blur: 32.0,
                spread: 0.0,
            },
            panel: Shadow {
                color: Color::rgba(0, 8, 20, 97),
                offset_x: 0.0,
                offset_y: 8.0,
                blur: 24.0,
                spread: 0.0,
            },
        },
        dock_radius: 18.0,
        glow: 0.3,
        contrast_backdrop: Color::rgba(201, 216, 240, 255),
    };

    pub const ALL: &[Theme] = &[PURE, COSMIC, DEEP_BLUE];
}

#[rustfmt::skip]
        pub(crate) const SRGB_TO_LINEAR: [f32; 256] = [0.000000, 0.000304, 0.000607, 0.000911, 0.001214, 0.001518, 0.001821, 0.002125, 0.002428, 0.002732, 0.003035, 0.003347, 0.003677, 0.004025, 0.004391, 0.004777, 0.005182, 0.005605, 0.006049, 0.006512, 0.006995, 0.007499, 0.008023, 0.008568, 0.009134, 0.009721, 0.010330, 0.010960, 0.011612, 0.012286, 0.012983, 0.013702, 0.014444, 0.015209, 0.015996, 0.016807, 0.017642, 0.018500, 0.019382, 0.020289, 0.021219, 0.022174, 0.023153, 0.024158, 0.025187, 0.026241, 0.027321, 0.028426, 0.029557, 0.030713, 0.031896, 0.033105, 0.034340, 0.035601, 0.036889, 0.038204, 0.039546, 0.040915, 0.042311, 0.043735, 0.045186, 0.046665, 0.048172, 0.049707, 0.051269, 0.052861, 0.054480, 0.056128, 0.057805, 0.059511, 0.061246, 0.063010, 0.064803, 0.066626, 0.068478, 0.070360, 0.072272, 0.074214, 0.076185, 0.078187, 0.080220, 0.082283, 0.084376, 0.086500, 0.088656, 0.090842, 0.093059, 0.095307, 0.097587, 0.099899, 0.102242, 0.104616, 0.107023, 0.109462, 0.111932, 0.114435, 0.116971, 0.119538, 0.122139, 0.124772, 0.127438, 0.130136, 0.132868, 0.135633, 0.138432, 0.141263, 0.144128, 0.147027, 0.149960, 0.152926, 0.155926, 0.158961, 0.162029, 0.165132, 0.168269, 0.171441, 0.174647, 0.177888, 0.181164, 0.184475, 0.187821, 0.191202, 0.194618, 0.198069, 0.201556, 0.205079, 0.208637, 0.212231, 0.215861, 0.219526, 0.223228, 0.226966, 0.230740, 0.234551, 0.238398, 0.242281, 0.246201, 0.250158, 0.254152, 0.258183, 0.262251, 0.266356, 0.270498, 0.274677, 0.278894, 0.283149, 0.287441, 0.291771, 0.296138, 0.300544, 0.304987, 0.309469, 0.313989, 0.318547, 0.323143, 0.327778, 0.332452, 0.337164, 0.341914, 0.346704, 0.351533, 0.356400, 0.361307, 0.366253, 0.371238, 0.376262, 0.381326, 0.386429, 0.391572, 0.396755, 0.401978, 0.407240, 0.412543, 0.417885, 0.423268, 0.428690, 0.434154, 0.439657, 0.445201, 0.450786, 0.456411, 0.462077, 0.467784, 0.473531, 0.479320, 0.485150, 0.491021, 0.496933, 0.502886, 0.508881, 0.514918, 0.520996, 0.527115, 0.533276, 0.539479, 0.545724, 0.552011, 0.558340, 0.564712, 0.571125, 0.577580, 0.584078, 0.590619, 0.597202, 0.603827, 0.610496, 0.617207, 0.623960, 0.630757, 0.637597, 0.644480, 0.651406, 0.658375, 0.665387, 0.672443, 0.679542, 0.686685, 0.693872, 0.701102, 0.708376, 0.715694, 0.723055, 0.730461, 0.737910, 0.745404, 0.752942, 0.760525, 0.768151, 0.775822, 0.783538, 0.791298, 0.799103, 0.806952, 0.814847, 0.822786, 0.830770, 0.838799, 0.846873, 0.854993, 0.863157, 0.871367, 0.879622, 0.887923, 0.896269, 0.904661, 0.913099, 0.921582, 0.930111, 0.938686, 0.947307, 0.955973, 0.964686, 0.973445, 0.982251, 0.991102, 1.000000];
