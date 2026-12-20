//! Responsive mode of the project browser: device presets, breakpoints and the fit of the emulated
//! viewport inside the page area.

use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::vec2f;

/// Smallest and largest CSS viewport side the device bar accepts.
pub(crate) const MIN_VIEWPORT: u32 = 200;
pub(crate) const MAX_VIEWPORT: u32 = 3840;
/// Margin kept around the emulated viewport inside the stage.
pub(crate) const STAGE_PADDING: f32 = 16.;
pub(crate) const DPR_CHOICES: [u8; 3] = [1, 2, 3];
/// Quick widths of the breakpoint ruler.
pub(crate) const WIDTH_CHIPS: [u32; 6] = [320, 375, 768, 1024, 1280, 1440];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DevicePreset {
    pub(crate) name: &'static str,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) dpr: u8,
}

pub(crate) const PRESETS: [DevicePreset; 7] = [
    DevicePreset {
        name: "iPhone SE",
        width: 375,
        height: 667,
        dpr: 2,
    },
    DevicePreset {
        name: "iPhone 14",
        width: 390,
        height: 844,
        dpr: 3,
    },
    DevicePreset {
        name: "Pixel 7",
        width: 412,
        height: 915,
        dpr: 3,
    },
    DevicePreset {
        name: "iPad",
        width: 768,
        height: 1024,
        dpr: 2,
    },
    DevicePreset {
        name: "iPad Pro",
        width: 1024,
        height: 1366,
        dpr: 2,
    },
    DevicePreset {
        name: "Laptop",
        width: 1280,
        height: 800,
        dpr: 1,
    },
    DevicePreset {
        name: "Desktop",
        width: 1440,
        height: 900,
        dpr: 1,
    },
];

const IPHONE_14: usize = 1;
/// Presets the "Ver como celular", "Ver como tablet" and "Ver como desktop" commands apply.
pub(crate) const PHONE_PRESET: usize = IPHONE_14;
pub(crate) const TABLET_PRESET: usize = 3;
pub(crate) const DESKTOP_PRESET: usize = 6;

/// One-click presets of the toolbar's quick menu, grouped by device class.
pub(crate) const QUICK_GROUPS: [(&str, &[usize]); 3] = [
    ("Celular", &[0, 1, 2]),
    ("Tablet", &[3, 4]),
    ("Desktop", &[5, 6]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Breakpoint {
    Mobile,
    Tablet,
    Desktop,
}

impl Breakpoint {
    pub(crate) const ALL: [Breakpoint; 3] =
        [Breakpoint::Mobile, Breakpoint::Tablet, Breakpoint::Desktop];

    pub(crate) fn for_width(width: u32) -> Self {
        match width {
            0..=639 => Breakpoint::Mobile,
            640..=1023 => Breakpoint::Tablet,
            _ => Breakpoint::Desktop,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Breakpoint::Mobile => "Mobile",
            Breakpoint::Tablet => "Tablet",
            Breakpoint::Desktop => "Desktop",
        }
    }

    pub(crate) fn range_label(self) -> &'static str {
        match self {
            Breakpoint::Mobile => "0 – 639",
            Breakpoint::Tablet => "640 – 1023",
            Breakpoint::Desktop => "≥ 1024",
        }
    }

    /// Share of the ruler, proportional to the range up to a 1440px viewport.
    pub(crate) fn ruler_weight(self) -> f32 {
        match self {
            Breakpoint::Mobile => 640.,
            Breakpoint::Tablet => 384.,
            Breakpoint::Desktop => 416.,
        }
    }
}

/// Responsive settings of one browser tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ResponsiveState {
    pub(crate) enabled: bool,
    /// Index into [`PRESETS`]; `None` is the free "Responsivo" size.
    pub(crate) preset: Option<usize>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) dpr: u8,
}

impl Default for ResponsiveState {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: Some(IPHONE_14),
            width: 390,
            height: 844,
            dpr: 3,
        }
    }
}

impl ResponsiveState {
    pub(crate) fn preset_label(&self) -> &'static str {
        self.preset
            .and_then(|index| PRESETS.get(index))
            .map_or("Responsivo", |preset| preset.name)
    }

    pub(crate) fn apply_preset(&mut self, preset: Option<usize>) {
        match preset.and_then(|index| PRESETS.get(index).map(|preset| (index, preset))) {
            Some((index, preset)) => {
                self.preset = Some(index);
                self.width = preset.width;
                self.height = preset.height;
                self.dpr = preset.dpr;
            }
            None => self.preset = None,
        }
    }

    pub(crate) fn set_size(&mut self, width: u32, height: u32) {
        self.width = width.clamp(MIN_VIEWPORT, MAX_VIEWPORT);
        self.height = height.clamp(MIN_VIEWPORT, MAX_VIEWPORT);
        // A device keeps its name in either orientation; any other size is a free size.
        let matches_preset = self
            .preset
            .and_then(|index| PRESETS.get(index))
            .is_some_and(|p| {
                (p.width, p.height) == (self.width, self.height)
                    || (p.height, p.width) == (self.width, self.height)
            });
        if !matches_preset {
            self.preset = None;
        }
    }

    pub(crate) fn set_width(&mut self, width: u32) {
        self.set_size(width, self.height);
    }

    pub(crate) fn rotate(&mut self) {
        self.set_size(self.height, self.width);
    }

    pub(crate) fn set_dpr(&mut self, dpr: u8) {
        if DPR_CHOICES.contains(&dpr) {
            self.dpr = dpr;
        }
    }

    pub(crate) fn breakpoint(&self) -> Breakpoint {
        Breakpoint::for_width(self.width)
    }

    pub(crate) fn is_mobile(&self) -> bool {
        self.breakpoint() == Breakpoint::Mobile
    }

    pub(crate) fn fit_scale(&self, stage: RectF) -> f32 {
        fit_scale(self.width, self.height, stage)
    }

    /// Where the page sits inside `stage`: scaled down to fit and centered.
    pub(crate) fn fitted_rect(&self, stage: RectF) -> RectF {
        let scale = self.fit_scale(stage);
        let size = vec2f(self.width as f32 * scale, self.height as f32 * scale);
        RectF::new(stage.center() - size / 2., size)
    }

    pub(crate) fn emulation(&self, scale: f32) -> Emulation {
        Emulation {
            width: self.width,
            height: self.height,
            dpr: self.dpr,
            mobile: self.is_mobile(),
            scale_permille: (scale * 1000.).round().clamp(1., MAX_EMULATION_PERMILLE) as u32,
        }
    }
}

/// Largest scale, never above 1, at which a `width`×`height` viewport fits the padded stage.
pub(crate) fn fit_scale(width: u32, height: u32, stage: RectF) -> f32 {
    let available_width = (stage.width() - 2. * STAGE_PADDING).max(1.);
    let available_height = (stage.height() - 2. * STAGE_PADDING).max(1.);
    let scale = (available_width / width.max(1) as f32)
        .min(available_height / height.max(1) as f32)
        .min(1.);
    scale.max(0.01)
}

/// Highest emulation scale, in thousandths: a page that fits at 100% on a high-DPI window is drawn
/// above 1.
const MAX_EMULATION_PERMILLE: f32 = 8000.;

/// Device metrics applied to a page through the DevTools Protocol. The scale is kept in
/// thousandths so repeated layouts with the same fit do not resend the override.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Emulation {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) dpr: u8,
    pub(crate) mobile: bool,
    pub(crate) scale_permille: u32,
}

impl Emulation {
    pub(crate) fn metrics_params(&self) -> String {
        serde_json::json!({
            "width": self.width,
            "height": self.height,
            "deviceScaleFactor": self.dpr,
            "mobile": self.mobile,
            "scale": self.scale_permille as f64 / 1000.,
        })
        .to_string()
    }

    pub(crate) fn touch_params(&self) -> String {
        serde_json::json!({
            "enabled": self.mobile,
            "maxTouchPoints": if self.mobile { 5 } else { 1 },
        })
        .to_string()
    }
}

pub(crate) const SET_METRICS: &str = "Emulation.setDeviceMetricsOverride";
pub(crate) const CLEAR_METRICS: &str = "Emulation.clearDeviceMetricsOverride";
pub(crate) const SET_TOUCH: &str = "Emulation.setTouchEmulationEnabled";
pub(crate) const TOUCH_OFF_PARAMS: &str = r#"{"enabled":false}"#;

/// Parses a typed viewport side, accepting only digits around optional spaces.
pub(crate) fn parse_side(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<u32>()
        .ok()
        .map(|side| side.clamp(MIN_VIEWPORT, MAX_VIEWPORT))
}

#[cfg(test)]
#[path = "responsive_tests.rs"]
mod tests;
