use std::path::Path;

use crate::config::ScenePreset;

/// Platform-independent 32-bit BGRA color entry whose memory layout matches
/// both Win32 `RGBQUAD` and little-endian Wayland `wl_shm::Format::Xrgb8888`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RgbQuad {
    pub b: u8,
    pub g: u8,
    pub r: u8,
    pub reserved: u8,
}

impl RgbQuad {
    #[inline]
    #[allow(dead_code)]
    pub const fn to_xrgb8888(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }
}

pub mod idx {
    pub const PANEL_BG: u8 = 240;
    pub const PANEL_BORDER: u8 = 241;
    pub const PANEL_HEADER_BG: u8 = 242;
    pub const TEXT_PRIMARY: u8 = 243;
    pub const TEXT_MUTED: u8 = 244;
    pub const ACCENT_GREEN: u8 = 245;
    pub const ACCENT_RED: u8 = 246;
    pub const ACCENT_AMBER: u8 = 247;
    pub const ART_BASE: u8 = 248;
    pub const ART_LEVELS: usize = 8;
}

const BAYER_4X4: [[f32; 4]; 4] = [
    [0.0 / 16.0, 8.0 / 16.0, 2.0 / 16.0, 10.0 / 16.0],
    [12.0 / 16.0, 4.0 / 16.0, 14.0 / 16.0, 6.0 / 16.0],
    [3.0 / 16.0, 11.0 / 16.0, 1.0 / 16.0, 9.0 / 16.0],
    [15.0 / 16.0, 7.0 / 16.0, 13.0 / 16.0, 5.0 / 16.0],
];

#[derive(Clone, Copy)]
struct Rgb(f32, f32, f32);

impl Rgb {
    const fn new(r: u8, g: u8, b: u8) -> Self {
        Self(r as f32, g as f32, b as f32)
    }

    fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self(
            self.0 + (other.0 - self.0) * t,
            self.1 + (other.1 - self.1) * t,
            self.2 + (other.2 - self.2) * t,
        )
    }

    fn lerp_smooth(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        // Gamma-2.0 perceptual interpolation avoids mid-transition brightness dips.
        let inv = 1.0 - t;
        Self(
            (self.0 * self.0 * inv + other.0 * other.0 * t).max(0.0).sqrt(),
            (self.1 * self.1 * inv + other.1 * other.1 * t).max(0.0).sqrt(),
            (self.2 * self.2 * inv + other.2 * other.2 * t).max(0.0).sqrt(),
        )
    }

    fn scale(self, k: f32) -> Self {
        Self(self.0 * k, self.1 * k, self.2 * k)
    }

    fn to_quad(self) -> RgbQuad {
        RgbQuad {
            b: (self.2 + 0.5).clamp(0.0, 255.0) as u8,
            g: (self.1 + 0.5).clamp(0.0, 255.0) as u8,
            r: (self.0 + 0.5).clamp(0.0, 255.0) as u8,
            reserved: 0,
        }
    }
}

fn sample_stops(stops: &[Rgb], t: f32) -> Rgb {
    let n = stops.len();
    if n == 0 {
        return Rgb::new(0, 0, 0);
    }
    if n == 1 {
        return stops[0];
    }
    let pos = t.clamp(0.0, 1.0) * (n - 1) as f32;
    let i = (pos.floor() as usize).min(n - 2);
    let frac = pos - i as f32;
    stops[i].lerp(stops[i + 1], frac)
}

fn sample_loop(stops: &[Rgb], t: f32) -> Rgb {
    let n = stops.len();
    if n == 0 {
        return Rgb::new(0, 0, 0);
    }
    let wrapped = t.rem_euclid(1.0) * n as f32;
    let i = wrapped.floor() as usize % n;
    let j = (i + 1) % n;
    let frac = wrapped - wrapped.floor();
    stops[i].lerp(stops[j], frac)
}

pub struct PaletteEngine {
    pub colors: [RgbQuad; 256],
    preset: ScenePreset,
    base_sky: [Rgb; 32],
    base_clouds: [Rgb; 32],
    base_aurora: [Rgb; 32],
    base_stars: [Rgb; 32],
    base_water: [Rgb; 64],
    base_sun: [Rgb; 32],
    base_ridge: [Rgb; 16],
    base_custom: [Rgb; 240],
    custom_cycles: Vec<CycleRange>,
    time: f32,
}

impl PaletteEngine {
    pub fn new(preset: ScenePreset, custom_data: Option<CustomPaletteData>) -> Self {
        let mut engine = Self {
            colors: [RgbQuad::default(); 256],
            preset,
            base_sky: [Rgb::new(0, 0, 0); 32],
            base_clouds: [Rgb::new(0, 0, 0); 32],
            base_aurora: [Rgb::new(0, 0, 0); 32],
            base_stars: [Rgb::new(0, 0, 0); 32],
            base_water: [Rgb::new(0, 0, 0); 64],
            base_sun: [Rgb::new(0, 0, 0); 32],
            base_ridge: [Rgb::new(0, 0, 0); 16],
            base_custom: [Rgb::new(0, 0, 0); 240],
            custom_cycles: Vec::new(),
            time: 0.0,
        };

        if preset == ScenePreset::CustomImage
            && let Some(data) = custom_data
        {
            for i in 0..240 {
                engine.base_custom[i] = Rgb::new(data.colors[i].r, data.colors[i].g, data.colors[i].b);
            }
            engine.custom_cycles = data.cycles;
        } else {
            let effective = if preset == ScenePreset::CustomImage {
                ScenePreset::DuskLake
            } else {
                preset
            };
            engine.preset = effective;
            engine.load_preset_ramps(effective);
        }

        engine.init_ui_palette();
        engine.apply_phase(true);
        engine
    }

    fn init_ui_palette(&mut self) {
        self.colors[idx::PANEL_BG as usize] = Rgb::new(13, 17, 26).to_quad();
        self.colors[idx::PANEL_BORDER as usize] = Rgb::new(48, 62, 88).to_quad();
        self.colors[idx::PANEL_HEADER_BG as usize] = Rgb::new(20, 27, 42).to_quad();
        self.colors[idx::TEXT_PRIMARY as usize] = Rgb::new(238, 243, 249).to_quad();
        self.colors[idx::TEXT_MUTED as usize] = Rgb::new(138, 154, 178).to_quad();
        self.colors[idx::ACCENT_GREEN as usize] = Rgb::new(74, 222, 128).to_quad();
        self.colors[idx::ACCENT_RED as usize] = Rgb::new(251, 113, 133).to_quad();
        self.colors[idx::ACCENT_AMBER as usize] = Rgb::new(251, 191, 36).to_quad();

        let art_stops = [
            Rgb::new(16, 21, 32),
            Rgb::new(36, 46, 66),
            Rgb::new(62, 77, 104),
            Rgb::new(92, 110, 140),
            Rgb::new(124, 145, 172),
            Rgb::new(160, 180, 202),
            Rgb::new(198, 214, 228),
            Rgb::new(240, 245, 250),
        ];
        for (i, c) in art_stops.iter().enumerate() {
            self.colors[idx::ART_BASE as usize + i] = c.to_quad();
        }
    }

    fn load_preset_ramps(&mut self, preset: ScenePreset) {
        let (sky_stops, cloud_stops, aurora_stops, water_stops, sun_stops, ridge_stops, star_color) =
            match preset {
                ScenePreset::AuroraFjord => (
                    &[
                        Rgb::new(6, 10, 22),
                        Rgb::new(8, 18, 36),
                        Rgb::new(12, 30, 52),
                        Rgb::new(16, 46, 68),
                        Rgb::new(24, 62, 82),
                        Rgb::new(36, 84, 98),
                    ][..],
                    &[
                        Rgb::new(12, 26, 48),
                        Rgb::new(18, 46, 70),
                        Rgb::new(24, 82, 92),
                        Rgb::new(40, 118, 114),
                        Rgb::new(26, 64, 84),
                        Rgb::new(14, 34, 58),
                    ][..],
                    &[
                        Rgb::new(10, 22, 42),
                        Rgb::new(18, 66, 78),
                        Rgb::new(32, 148, 118),
                        Rgb::new(72, 228, 158),
                        Rgb::new(120, 246, 198),
                        Rgb::new(88, 168, 218),
                        Rgb::new(112, 98, 204),
                        Rgb::new(42, 38, 96),
                    ][..],
                    &[
                        Rgb::new(5, 14, 28),
                        Rgb::new(8, 24, 42),
                        Rgb::new(12, 42, 62),
                        Rgb::new(20, 74, 84),
                        Rgb::new(34, 118, 104),
                        Rgb::new(54, 146, 126),
                        Rgb::new(30, 88, 96),
                        Rgb::new(16, 46, 66),
                        Rgb::new(10, 26, 48),
                        Rgb::new(22, 38, 72),
                        Rgb::new(44, 56, 108),
                        Rgb::new(18, 32, 60),
                    ][..],
                    &[
                        Rgb::new(48, 92, 128),
                        Rgb::new(98, 146, 182),
                        Rgb::new(164, 206, 228),
                        Rgb::new(224, 242, 250),
                        Rgb::new(182, 218, 236),
                        Rgb::new(112, 158, 192),
                    ][..],
                    &[
                        Rgb::new(18, 34, 52),
                        Rgb::new(12, 26, 42),
                        Rgb::new(8, 18, 32),
                        Rgb::new(5, 11, 22),
                    ][..],
                    Rgb::new(226, 246, 255),
                ),
                ScenePreset::SunsetMesa => (
                    &[
                        Rgb::new(24, 12, 32),
                        Rgb::new(62, 22, 46),
                        Rgb::new(122, 38, 52),
                        Rgb::new(184, 68, 48),
                        Rgb::new(228, 118, 52),
                        Rgb::new(248, 178, 78),
                    ][..],
                    &[
                        Rgb::new(72, 28, 44),
                        Rgb::new(128, 48, 48),
                        Rgb::new(196, 86, 46),
                        Rgb::new(244, 146, 68),
                        Rgb::new(252, 194, 108),
                        Rgb::new(212, 108, 56),
                        Rgb::new(136, 54, 48),
                    ][..],
                    &[
                        Rgb::new(92, 32, 48),
                        Rgb::new(152, 58, 52),
                        Rgb::new(214, 106, 58),
                        Rgb::new(244, 162, 82),
                        Rgb::new(196, 88, 54),
                        Rgb::new(118, 44, 50),
                    ][..],
                    &[
                        Rgb::new(28, 14, 24),
                        Rgb::new(54, 20, 30),
                        Rgb::new(98, 34, 34),
                        Rgb::new(146, 58, 38),
                        Rgb::new(194, 96, 48),
                        Rgb::new(226, 134, 64),
                        Rgb::new(166, 72, 42),
                        Rgb::new(104, 38, 34),
                        Rgb::new(58, 22, 30),
                    ][..],
                    &[
                        Rgb::new(186, 72, 44),
                        Rgb::new(232, 126, 56),
                        Rgb::new(252, 186, 92),
                        Rgb::new(255, 236, 176),
                        Rgb::new(248, 176, 86),
                        Rgb::new(214, 102, 52),
                    ][..],
                    &[
                        Rgb::new(92, 34, 34),
                        Rgb::new(68, 24, 28),
                        Rgb::new(42, 16, 22),
                        Rgb::new(24, 10, 16),
                    ][..],
                    Rgb::new(255, 230, 196),
                ),
                ScenePreset::RainyNeon => (
                    &[
                        Rgb::new(8, 10, 18),
                        Rgb::new(14, 18, 34),
                        Rgb::new(22, 26, 48),
                        Rgb::new(34, 34, 64),
                        Rgb::new(52, 38, 76),
                        Rgb::new(72, 44, 88),
                    ][..],
                    &[
                        Rgb::new(18, 24, 44),
                        Rgb::new(28, 38, 66),
                        Rgb::new(44, 52, 88),
                        Rgb::new(76, 54, 104),
                        Rgb::new(112, 62, 118),
                        Rgb::new(64, 46, 92),
                        Rgb::new(26, 32, 56),
                    ][..],
                    &[
                        Rgb::new(14, 24, 44),
                        Rgb::new(20, 62, 88),
                        Rgb::new(34, 118, 146),
                        Rgb::new(74, 178, 196),
                        Rgb::new(168, 84, 164),
                        Rgb::new(218, 92, 152),
                        Rgb::new(112, 56, 128),
                        Rgb::new(32, 38, 72),
                    ][..],
                    &[
                        Rgb::new(7, 10, 20),
                        Rgb::new(12, 18, 34),
                        Rgb::new(18, 36, 58),
                        Rgb::new(28, 68, 96),
                        Rgb::new(44, 112, 134),
                        Rgb::new(24, 48, 78),
                        Rgb::new(46, 32, 74),
                        Rgb::new(98, 46, 98),
                        Rgb::new(148, 56, 112),
                        Rgb::new(62, 34, 78),
                        Rgb::new(18, 24, 46),
                    ][..],
                    &[
                        Rgb::new(82, 56, 116),
                        Rgb::new(142, 72, 142),
                        Rgb::new(218, 98, 156),
                        Rgb::new(122, 206, 224),
                        Rgb::new(236, 184, 228),
                        Rgb::new(92, 164, 196),
                    ][..],
                    &[
                        Rgb::new(32, 28, 52),
                        Rgb::new(22, 20, 38),
                        Rgb::new(14, 14, 28),
                        Rgb::new(8, 9, 18),
                    ][..],
                    Rgb::new(190, 232, 255),
                ),
                ScenePreset::DuskLake | ScenePreset::CustomImage => (
                    &[
                        Rgb::new(10, 14, 34),
                        Rgb::new(18, 25, 58),
                        Rgb::new(34, 38, 86),
                        Rgb::new(66, 48, 108),
                        Rgb::new(118, 66, 118),
                        Rgb::new(184, 98, 104),
                        Rgb::new(230, 142, 92),
                    ][..],
                    &[
                        Rgb::new(32, 34, 68),
                        Rgb::new(54, 48, 92),
                        Rgb::new(98, 68, 112),
                        Rgb::new(166, 102, 116),
                        Rgb::new(224, 142, 112),
                        Rgb::new(242, 174, 128),
                        Rgb::new(188, 116, 118),
                        Rgb::new(112, 72, 108),
                        Rgb::new(58, 48, 88),
                    ][..],
                    &[
                        Rgb::new(16, 26, 56),
                        Rgb::new(22, 48, 82),
                        Rgb::new(32, 92, 118),
                        Rgb::new(60, 146, 142),
                        Rgb::new(98, 176, 152),
                        Rgb::new(72, 132, 148),
                        Rgb::new(56, 76, 122),
                        Rgb::new(28, 38, 76),
                    ][..],
                    &[
                        Rgb::new(9, 20, 44),
                        Rgb::new(13, 30, 62),
                        Rgb::new(19, 44, 86),
                        Rgb::new(27, 66, 112),
                        Rgb::new(38, 92, 134),
                        Rgb::new(56, 118, 146),
                        Rgb::new(82, 134, 152),
                        Rgb::new(48, 88, 126),
                        Rgb::new(26, 54, 96),
                        Rgb::new(14, 34, 68),
                        Rgb::new(22, 40, 74),
                        Rgb::new(46, 58, 98),
                        Rgb::new(92, 76, 108),
                        Rgb::new(44, 48, 84),
                        Rgb::new(18, 32, 64),
                    ][..],
                    &[
                        Rgb::new(142, 78, 86),
                        Rgb::new(196, 112, 82),
                        Rgb::new(236, 158, 92),
                        Rgb::new(252, 206, 132),
                        Rgb::new(255, 240, 192),
                        Rgb::new(252, 212, 140),
                        Rgb::new(234, 154, 94),
                        Rgb::new(182, 98, 84),
                    ][..],
                    &[
                        Rgb::new(48, 42, 78),
                        Rgb::new(38, 34, 66),
                        Rgb::new(28, 26, 54),
                        Rgb::new(20, 20, 42),
                        Rgb::new(14, 15, 32),
                        Rgb::new(9, 11, 24),
                    ][..],
                    Rgb::new(244, 240, 224),
                ),
            };

        for i in 0..32 {
            self.base_sky[i] = sample_stops(sky_stops, i as f32 / 31.0);
            self.base_clouds[i] = sample_loop(cloud_stops, i as f32 / 32.0);
            self.base_aurora[i] = sample_loop(aurora_stops, i as f32 / 32.0);
            let phase = (i as f32 / 32.0) * std::f32::consts::TAU;
            let glow = (0.5 + 0.5 * phase.sin()).powf(4.0);
            self.base_stars[i] = self.base_sky[0].lerp(star_color, glow);
            self.base_sun[i] = sample_loop(sun_stops, i as f32 / 32.0);
        }
        for i in 0..64 {
            self.base_water[i] = sample_loop(water_stops, i as f32 / 64.0);
        }
        for i in 0..16 {
            self.base_ridge[i] = sample_stops(ridge_stops, i as f32 / 15.0);
        }
    }

    pub fn tick(&mut self, dt_secs: f32, speed: f32, blend_shift: bool) {
        let step = (dt_secs * speed).clamp(0.0, 2.0);
        self.time += step;
        if self.time > 100_000.0 {
            self.time = self.time.rem_euclid(10_000.0);
        }
        self.apply_phase(blend_shift);
    }

    fn apply_phase(&mut self, blend_shift: bool) {
        let t = self.time;

        if self.preset == ScenePreset::CustomImage {
            if self.custom_cycles.is_empty() {
                // Static raster image: subtle atmospheric brightness shimmer.
                let breath = 0.96 + 0.04 * (t * 0.45).sin();
                for i in 0..240 {
                    self.colors[i] = self.base_custom[i].scale(breath).to_quad();
                }
            } else {
                // Ported directly from jhuckaby/canvascycle palette.js (BlendShift + reverse 0..=5).
                let mut work = [Rgb::new(0, 0, 0); 240];
                work.copy_from_slice(&self.base_custom);
                let time_ms = t * 1000.0;

                for cyc in &self.custom_cycles {
                    if cyc.high <= cyc.low || cyc.high >= 240 || cyc.rate <= 0.0 {
                        continue;
                    }
                    let size = (cyc.high - cyc.low + 1) as f32;
                    let cycle_rate = cyc.rate / 280.0;
                    let raw = (time_ms / (1000.0 / cycle_rate)).max(0.0);
                    let amount = match cyc.reverse {
                        3 => {
                            let m = dfloat_mod(raw, size * 2.0);
                            if m >= size { size * 2.0 - m } else { m }
                        }
                        4 => {
                            let m = dfloat_mod(raw, size);
                            ((m * std::f32::consts::TAU / size).sin() + 1.0) * (size * 0.25)
                        }
                        5 => {
                            let m = dfloat_mod(raw, size);
                            ((m * std::f32::consts::TAU / size).sin() + 1.0) * (size * 0.5)
                        }
                        _ => dfloat_mod(raw, size),
                    };

                    if cyc.reverse == 2 {
                        reverse_colors(&mut work, cyc.low, cyc.high);
                    }
                    if blend_shift {
                        blend_shift_colors(&mut work, cyc.low, cyc.high, amount);
                    } else {
                        shift_colors(&mut work, cyc.low, cyc.high, amount);
                    }
                    if cyc.reverse == 2 {
                        reverse_colors(&mut work, cyc.low, cyc.high);
                    }
                }

                for i in 0..240 {
                    self.colors[i] = work[i].to_quad();
                }
            }
            return;
        }

        // Sky breathing (0..32)
        let sky_shift = (t * 0.18).sin() * 0.08;
        let sky_warm = 0.5 + 0.5 * (t * 0.09).sin();
        let warm_target = match self.preset {
            ScenePreset::AuroraFjord => Rgb::new(72, 182, 168),
            ScenePreset::SunsetMesa => Rgb::new(255, 196, 108),
            ScenePreset::RainyNeon => Rgb::new(164, 88, 174),
            _ => Rgb::new(242, 160, 108),
        };
        for i in 0..32 {
            let base = self.base_sky[i];
            let warmed = base.lerp(warm_target, sky_warm * 0.08 * (i as f32 / 31.0));
            let pos = ((i as f32 / 31.0) + sky_shift * (1.0 - i as f32 / 40.0)).clamp(0.0, 1.0);
            self.colors[i] = warmed.lerp(sample_stops(&self.base_sky, pos), 0.35).to_quad();
        }

        // Clouds (32..64)
        apply_procedural_cycle(&mut self.colors, 32, &self.base_clouds, t * 1.4, false, blend_shift);

        // Aurora / upper atmosphere (64..96)
        let aurora_speed = if self.preset == ScenePreset::AuroraFjord {
            2.6
        } else {
            1.9
        };
        apply_procedural_cycle(&mut self.colors, 64, &self.base_aurora, t * aurora_speed, true, blend_shift);

        // Stars (96..128)
        apply_procedural_cycle(&mut self.colors, 96, &self.base_stars, t * 3.1, true, blend_shift);

        // Flowing water / rain ripples (128..192)
        let water_speed = if self.preset == ScenePreset::RainyNeon {
            6.8
        } else {
            5.2
        };
        apply_procedural_cycle(&mut self.colors, 128, &self.base_water, t * water_speed, false, blend_shift);

        // Sun / moon / neon reflection shimmer (192..224)
        let sun_pulse = 0.94 + 0.06 * (t * 0.8).sin();
        let mut sun_work = self.base_sun;
        if blend_shift {
            blend_shift_colors(&mut sun_work, 0, 31, (t * 3.6).rem_euclid(32.0));
        } else {
            shift_colors(&mut sun_work, 0, 31, (t * 3.6).rem_euclid(32.0));
        }
        for i in 0..32 {
            self.colors[192 + i] = sun_work[i].scale(sun_pulse).to_quad();
        }

        // Ridge breathing (224..240)
        let ridge_tint = 0.5 + 0.5 * (t * 0.14).cos();
        let tint_color = match self.preset {
            ScenePreset::SunsetMesa => Rgb::new(84, 34, 36),
            ScenePreset::AuroraFjord => Rgb::new(22, 54, 68),
            ScenePreset::RainyNeon => Rgb::new(42, 34, 68),
            _ => Rgb::new(34, 46, 78),
        };
        for i in 0..16 {
            self.colors[224 + i] = self.base_ridge[i].lerp(tint_color, ridge_tint * 0.12).to_quad();
        }
    }
}

#[derive(Clone, Copy)]
pub struct RgbQuadRaw {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Clone, Copy)]
pub struct CycleRange {
    pub low: usize,
    pub high: usize,
    pub rate: f32,
    pub reverse: i32,
}

#[inline]
fn dfloat_mod(a: f32, b: f32) -> f32 {
    a.rem_euclid(b.max(1e-6))
}

fn reverse_colors(colors: &mut [Rgb], low: usize, high: usize) {
    let count = high - low + 1;
    for i in 0..(count / 2) {
        colors.swap(low + i, high - i);
    }
}

fn shift_colors(colors: &mut [Rgb], low: usize, high: usize, amount: f32) {
    let steps = amount.floor().max(0.0) as usize;
    let len = high - low + 1;
    if len <= 1 || steps == 0 {
        return;
    }
    let k = steps % len;
    for _ in 0..k {
        let temp = colors[high];
        for j in (low..high).rev() {
            colors[j + 1] = colors[j];
        }
        colors[low] = temp;
    }
}

/// Smooth sub-step BlendShift: shifts by `floor(amount)`, then cross-fades
/// each entry toward its neighbor using full-precision fractional phase and
/// gamma-2.0 perceptual blending (eliminating quantization steps and brightness dips).
fn blend_shift_colors(colors: &mut [Rgb], low: usize, high: usize, amount: f32) {
    if high <= low {
        return;
    }
    shift_colors(colors, low, high, amount);
    let frac = (amount - amount.floor()).clamp(0.0, 1.0);
    let temp = colors[high];
    for j in (low..high).rev() {
        colors[j + 1] = colors[j + 1].lerp_smooth(colors[j], frac);
    }
    colors[low] = colors[low].lerp_smooth(temp, frac);
}

fn apply_procedural_cycle<const N: usize>(
    dst: &mut [RgbQuad; 256],
    dst_offset: usize,
    src: &[Rgb; N],
    amount: f32,
    reverse: bool,
    blend_shift: bool,
) {
    let mut work = *src;
    let amt = amount.rem_euclid(N as f32);
    if reverse {
        reverse_colors(&mut work, 0, N - 1);
    }
    if blend_shift {
        blend_shift_colors(&mut work, 0, N - 1, amt);
    } else {
        shift_colors(&mut work, 0, N - 1, amt);
    }
    if reverse {
        reverse_colors(&mut work, 0, N - 1);
    }
    for i in 0..N {
        dst[dst_offset + i] = work[i].to_quad();
    }
}

pub struct CustomPaletteData {
    pub colors: [RgbQuadRaw; 240],
    pub cycles: Vec<CycleRange>,
}

#[inline]
fn hash2d(x: u32, y: u32) -> u32 {
    let mut n = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    n ^ (n >> 16)
}

#[inline]
fn bayer(x: usize, y: usize) -> f32 {
    BAYER_4X4[y & 3][x & 3]
}

/// Builds either a quantized custom image (PNG/JPG/BMP/WebP/GIF),
/// an original Mark Ferrari Canvas Cycle `.json` scene with authentic palette cycling,
/// or one of the built-in procedural animated landscapes.
pub fn build_background(
    preset: ScenePreset,
    custom_path: Option<&str>,
    width: usize,
    height: usize,
    stride: usize,
) -> (Vec<u8>, Option<CustomPaletteData>, Option<String>) {
    if preset == ScenePreset::CustomImage {
        if let Some(path) = custom_path
            && !path.trim().is_empty()
        {
            let lower = path.trim().to_ascii_lowercase();
            let res = if lower.ends_with(".json") {
                load_canvas_cycle_json(path, width, height, stride)
            } else {
                load_and_quantize_image(path, width, height, stride).map(|(buf, colors)| {
                    (
                        buf,
                        CustomPaletteData {
                            colors,
                            cycles: Vec::new(),
                        },
                    )
                })
            };
            match res {
                Ok((buf, data)) => return (buf, Some(data), None),
                Err(err) => {
                    let fallback = generate_scene(ScenePreset::DuskLake, width, height, stride);
                    return (fallback, None, Some(err));
                }
            }
        }
        let fallback = generate_scene(ScenePreset::DuskLake, width, height, stride);
        return (
            fallback,
            None,
            Some("No custom image selected; using Dusk Lake".into()),
        );
    }

    (generate_scene(preset, width, height, stride), None, None)
}

/// Loads an EffectGames / Mark Ferrari Canvas Cycle JSON file:
/// `{ "width": W, "height": H, "colors": [[r,g,b],...], "cycles": [{"low":L,"high":H,"rate":R,"reverse":0|2}], "pixels": [...] }`
/// Cover-fits using nearest-neighbor so classic pixel-art stays razor-sharp,
/// and remaps any pixels in reserved UI slice `240..255` to their nearest color in `0..240`.
fn load_canvas_cycle_json(
    path: &str,
    out_w: usize,
    out_h: usize,
    stride: usize,
) -> Result<(Vec<u8>, CustomPaletteData), String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("Read JSON failed: {e}"))?;
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid Canvas Cycle JSON: {e}"))?;

    let src_w = v
        .get("width")
        .and_then(|x| x.as_u64())
        .ok_or("Missing width in JSON")? as usize;
    let src_h = v
        .get("height")
        .and_then(|x| x.as_u64())
        .ok_or("Missing height in JSON")? as usize;
    if src_w == 0 || src_h == 0 {
        return Err("Invalid zero dimensions in JSON".into());
    }

    let colors_arr = v
        .get("colors")
        .and_then(|x| x.as_array())
        .ok_or("Missing colors array in JSON")?;
    let mut full_pal = [RgbQuadRaw { r: 0, g: 0, b: 0 }; 256];
    for (i, entry) in colors_arr.iter().take(256).enumerate() {
        if let Some(rgb) = entry.as_array()
            && rgb.len() >= 3
        {
            full_pal[i] = RgbQuadRaw {
                r: rgb[0].as_u64().unwrap_or(0).min(255) as u8,
                g: rgb[1].as_u64().unwrap_or(0).min(255) as u8,
                b: rgb[2].as_u64().unwrap_or(0).min(255) as u8,
            };
        }
    }

    let mut colors = [RgbQuadRaw { r: 0, g: 0, b: 0 }; 240];
    colors.copy_from_slice(&full_pal[..240]);

    // Precompute remap table so indices 240..255 map to nearest color in 0..240.
    let mut remap = [0u8; 256];
    for i in 0..240 {
        remap[i] = i as u8;
    }
    for i in 240..256 {
        let target = full_pal[i];
        let mut best_idx = 0u8;
        let mut best_dist = i64::MAX;
        for (j, cand) in colors.iter().enumerate() {
            let dr = target.r as i64 - cand.r as i64;
            let dg = target.g as i64 - cand.g as i64;
            let db = target.b as i64 - cand.b as i64;
            let d = dr * dr + dg * dg + db * db;
            if d < best_dist {
                best_dist = d;
                best_idx = j as u8;
            }
        }
        remap[i] = best_idx;
    }

    let pixels_arr = v
        .get("pixels")
        .and_then(|x| x.as_array())
        .ok_or("Missing pixels array in JSON")?;
    if pixels_arr.len() < src_w * src_h {
        return Err("pixels array shorter than width*height".into());
    }

    // Cover-fit nearest-neighbor sampling to preserve crisp Mark Ferrari pixel-art.
    let scale = (out_w as f64 / src_w as f64).max(out_h as f64 / src_h as f64);
    let view_w = out_w as f64 / scale;
    let view_h = out_h as f64 / scale;
    let off_x = ((src_w as f64 - view_w) * 0.5).max(0.0);
    let off_y = ((src_h as f64 - view_h) * 0.5).max(0.0);

    let mut out = vec![0u8; stride * out_h];
    for y in 0..out_h {
        let sy = ((y as f64 / scale + off_y) as usize).min(src_h - 1);
        let dst_row = y * stride;
        let src_row = sy * src_w;
        for x in 0..out_w {
            let sx = ((x as f64 / scale + off_x) as usize).min(src_w - 1);
            let idx_raw = pixels_arr[src_row + sx].as_u64().unwrap_or(0).min(255) as usize;
            out[dst_row + x] = remap[idx_raw];
        }
    }

    let mut cycles = Vec::new();
    if let Some(cyc_arr) = v.get("cycles").and_then(|x| x.as_array()) {
        for c in cyc_arr {
            let low = c.get("low").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let high = c.get("high").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let rate_raw = c.get("rate").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
            let reverse = c.get("reverse").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            if rate_raw > 0.0 && high > low && high < 240 {
                // Store raw Canvas Cycle rate directly (divided by 280.0 in apply_phase).
                cycles.push(CycleRange {
                    low,
                    high,
                    rate: rate_raw.clamp(1.0, 20_000.0),
                    reverse,
                });
            }
        }
    }

    Ok((out, CustomPaletteData { colors, cycles }))
}

/// Loads PNG/JPG/BMP/WebP/GIF via built-in WIC, cover-fits to target size,
/// and Bayer-dithers into a fixed 6x8x5 (240-entry) palette preserving 240..255 for UI.
fn load_and_quantize_image(
    path: &str,
    out_w: usize,
    out_h: usize,
    stride: usize,
) -> Result<(Vec<u8>, [RgbQuadRaw; 240]), String> {
    if !Path::new(path).exists() {
        return Err("Custom image file does not exist".into());
    }

    let rgba = decode_cover_fit_rgba(path, out_w, out_h)?;

    // Build 6x8x5 = 240 color uniform perceptual cube palette.
    let mut pal = [RgbQuadRaw { r: 0, g: 0, b: 0 }; 240];
    for r in 0..6 {
        for g in 0..8 {
            for b in 0..5 {
                let i = (r * 8 + g) * 5 + b;
                pal[i] = RgbQuadRaw {
                    r: (r * 255 / 5) as u8,
                    g: (g * 255 / 7) as u8,
                    b: (b * 255 / 4) as u8,
                };
            }
        }
    }

    let mut out = vec![0u8; stride * out_h];
    for y in 0..out_h {
        let dst_row = y * stride;
        let src_row = y * out_w * 4;
        for x in 0..out_w {
            let d = bayer(x, y) - 0.5;
            let p = src_row + x * 4;
            let rf = rgba[p] as f32 / 255.0 * 5.0 + d * 0.9;
            let gf = rgba[p + 1] as f32 / 255.0 * 7.0 + d * 0.9;
            let bf = rgba[p + 2] as f32 / 255.0 * 4.0 + d * 0.9;
            let ri = rf.round().clamp(0.0, 5.0) as usize;
            let gi = gf.round().clamp(0.0, 7.0) as usize;
            let bi = bf.round().clamp(0.0, 4.0) as usize;
            out[dst_row + x] = ((ri * 8 + gi) * 5 + bi) as u8;
        }
    }

    Ok((out, pal))
}

#[cfg(windows)]
fn decode_cover_fit_rgba(path: &str, out_w: usize, out_h: usize) -> Result<Vec<u8>, String> {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
        WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::core::HSTRING;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC init failed: {e}"))?;

        let wide_path = HSTRING::from(path);
        let decoder = factory
            .CreateDecoderFromFilename(
                &wide_path,
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|e| format!("Could not decode image: {e}"))?;

        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("Could not read image frame: {e}"))?;

        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame
            .GetSize(&mut src_w, &mut src_h)
            .map_err(|e| format!("Could not get image size: {e}"))?;
        if src_w == 0 || src_h == 0 {
            return Err("Image has zero dimensions".into());
        }

        // Cover-fit scaling to fill the monitor completely without distortion.
        let scale = (out_w as f64 / src_w as f64).max(out_h as f64 / src_h as f64);
        let scaled_w = ((src_w as f64 * scale).ceil() as u32).max(out_w as u32);
        let scaled_h = ((src_h as f64 * scale).ceil() as u32).max(out_h as u32);

        let scaler = factory
            .CreateBitmapScaler()
            .map_err(|e| format!("WIC scaler failed: {e}"))?;
        scaler
            .Initialize(&frame, scaled_w, scaled_h, WICBitmapInterpolationModeFant)
            .map_err(|e| format!("WIC scale init failed: {e}"))?;

        let converter = factory
            .CreateFormatConverter()
            .map_err(|e| format!("WIC converter failed: {e}"))?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("WIC convert failed: {e}"))?;

        let crop_x = ((scaled_w - out_w as u32) / 2) as i32;
        let crop_y = ((scaled_h - out_h as u32) / 2) as i32;
        let rect = windows::Win32::Graphics::Imaging::WICRect {
            X: crop_x,
            Y: crop_y,
            Width: out_w as i32,
            Height: out_h as i32,
        };

        let rgba_stride = (out_w * 4) as u32;
        let mut pixels = vec![0u8; out_w * out_h * 4];
        converter
            .CopyPixels(&rect, rgba_stride, &mut pixels)
            .map_err(|e| format!("WIC CopyPixels failed: {e}"))?;
        Ok(pixels)
    }
}

#[cfg(not(windows))]
fn decode_cover_fit_rgba(path: &str, out_w: usize, out_h: usize) -> Result<Vec<u8>, String> {
    let img = image::open(path).map_err(|e| format!("Could not decode image: {e}"))?;
    let resized = img.resize_to_fill(
        out_w as u32,
        out_h as u32,
        image::imageops::FilterType::Lanczos3,
    );
    Ok(resized.into_rgba8().into_raw())
}

/// Generates a static 8-bit indexed Mark Ferrari scene once on startup or preset change.
pub fn generate_scene(
    preset: ScenePreset,
    width: usize,
    height: usize,
    stride: usize,
) -> Vec<u8> {
    let mut buf = vec![0u8; stride * height];
    let w_f = width.max(1) as f32;
    let h_f = height.max(1) as f32;
    let horizon_y = (height as f32 * if preset == ScenePreset::RainyNeon { 0.58 } else { 0.56 }) as usize;
    let horizon_f = horizon_y as f32;

    let (sun_x, sun_y, sun_r) = match preset {
        ScenePreset::AuroraFjord => (w_f * 0.34, h_f * 0.28, (w_f.min(h_f) * 0.055).max(24.0)),
        ScenePreset::SunsetMesa => (w_f * 0.50, h_f * 0.45, (w_f.min(h_f) * 0.115).max(38.0)),
        ScenePreset::RainyNeon => (w_f * 0.72, h_f * 0.38, (w_f.min(h_f) * 0.072).max(28.0)),
        _ => (w_f * 0.62, h_f * 0.43, (w_f.min(h_f) * 0.088).max(32.0)),
    };

    let mut far_ridge = vec![horizon_y; width];
    let mut mid_ridge = vec![horizon_y; width];
    let mut fore_ridge = vec![horizon_y + 1; width];

    for x in 0..width {
        let u = x as f32 / w_f;
        match preset {
            ScenePreset::RainyNeon => {
                // Stylized distant city skyline blocks
                let blk1 = (x / 34) as u32;
                let h1 = 0.04 + (hash2d(blk1, 7) % 100) as f32 / 100.0 * 0.13;
                far_ridge[x] = horizon_y.saturating_sub((h1 * h_f) as usize);

                let blk2 = (x / 22) as u32;
                let h2 = if hash2d(blk2, 19) % 5 == 0 {
                    0.01
                } else {
                    0.02 + (hash2d(blk2, 31) % 100) as f32 / 100.0 * 0.085
                };
                mid_ridge[x] = horizon_y.saturating_sub((h2 * h_f) as usize);
            }
            ScenePreset::SunsetMesa => {
                // Stepped flat-topped canyon mesas
                let plateau = ((u * 5.2 + 0.3).sin()).clamp(-0.6, 0.6);
                let far_h = 0.07 + plateau.abs() * 0.08;
                far_ridge[x] = horizon_y.saturating_sub((far_h * h_f) as usize);

                let gap = (-(u - 0.5).powi(2) / 0.045).exp();
                let step_raw = ((u * 8.0 + 1.2).cos()).clamp(-0.5, 0.5);
                let mid_h = (0.065 + step_raw.abs() * 0.09) * (1.0 - 0.72 * gap);
                mid_ridge[x] = horizon_y.saturating_sub((mid_h * h_f) as usize);
            }
            ScenePreset::AuroraFjord => {
                // Sharper jagged alpine fjord peaks
                let far_h = 0.05
                    + 0.09 * (u * 6.5 + 0.9).sin().abs().powf(0.75)
                    + 0.03 * (u * 19.0 + 2.2).cos().abs();
                far_ridge[x] = horizon_y.saturating_sub((far_h * h_f) as usize);

                let mid_h = 0.025
                    + 0.065 * (u * 9.8 + 0.4).cos().abs().powf(0.8)
                    + 0.015 * (u * 31.0).sin().abs();
                mid_ridge[x] = horizon_y.saturating_sub((mid_h * h_f) as usize);
            }
            _ => {
                let far_h = 0.06
                    + 0.045 * (u * 7.2 + 0.6).sin().abs()
                    + 0.025 * (u * 17.5 + 2.1).sin()
                    + 0.012 * (u * 38.0).cos();
                far_ridge[x] = horizon_y.saturating_sub((far_h * h_f).max(0.0) as usize);

                let mid_h = 0.032
                    + 0.030 * (u * 10.4 + 1.9).cos().abs()
                    + 0.014 * (u * 29.0 + 0.7).sin()
                    + 0.008 * (u * 61.0).cos();
                let sun_gap = (-(u - 0.62).powi(2) / 0.03).exp();
                let adj_mid = (mid_h * (1.0 - 0.58 * sun_gap)).max(0.006);
                mid_ridge[x] = horizon_y.saturating_sub((adj_mid * h_f) as usize);
            }
        }

        if preset != ScenePreset::RainyNeon {
            let left_mask = ((0.22 - u) / 0.22).clamp(0.0, 1.0);
            let right_mask = ((u - 0.84) / 0.16).clamp(0.0, 1.0);
            let shore_h = (left_mask.powf(1.8) * 0.055 + right_mask.powf(2.0) * 0.042)
                * (0.75 + 0.25 * (u * 48.0).sin().abs());
            let spike = if shore_h > 0.008 && (x % 7 == 0 || x % 11 == 3) {
                (hash2d(x as u32, 91) % 14) as usize
            } else {
                0
            };
            let extra = if shore_h > 0.004 {
                (shore_h * h_f) as usize + spike
            } else {
                0
            };
            fore_ridge[x] = if extra > 0 {
                horizon_y.saturating_sub(extra)
            } else {
                horizon_y + 1
            };
        }
    }

    for y in 0..height {
        let row_start = y * stride;
        let yf = y as f32;

        if y < horizon_y {
            let sky_t = (yf / horizon_f.max(1.0)).clamp(0.0, 1.0);
            for x in 0..width {
                let xf = x as f32;
                let u = xf / w_f;
                let b = bayer(x, y);

                let mut pixel = (sky_t * 31.0 + (b - 0.5) * 1.4).clamp(0.0, 31.0) as u8;

                // Twinkling stars
                let star_limit = if preset == ScenePreset::AuroraFjord {
                    0.72
                } else {
                    0.56
                };
                if sky_t < star_limit {
                    let star_h = hash2d(x as u32 / 2, y as u32 / 2);
                    let mask = if preset == ScenePreset::AuroraFjord {
                        0xFF
                    } else {
                        0x1FF
                    };
                    if star_h & mask == 0 && (x & 1 == 0) && (y & 1 == 0) {
                        let phase = ((star_h >> 9) & 31) as u8;
                        if (1.0 - sky_t / star_limit)
                            > (hash2d(x as u32, y as u32) as f32 / u32::MAX as f32) * 0.85
                        {
                            pixel = 96 + phase;
                        }
                    }
                }

                // Aurora / upper atmospheric veil
                let (band_min, band_max, band_w_base) = if preset == ScenePreset::AuroraFjord {
                    (0.05, 0.62, 0.16)
                } else {
                    (0.08, 0.44, 0.11)
                };
                if sky_t > band_min && sky_t < band_max {
                    let wave1 = (u * 5.2 + 0.4).sin() * 0.055;
                    let wave2 = (u * 11.7 + 1.8).cos() * 0.025;
                    let band_center = (band_min + band_max) * 0.5 + wave1 + wave2;
                    let dist = (sky_t - band_center).abs();
                    let band_w = band_w_base + 0.03 * (u * 4.0).sin();
                    if dist < band_w {
                        let intensity = 1.0 - dist / band_w;
                        let cutoff = if preset == ScenePreset::AuroraFjord {
                            0.22
                        } else {
                            0.34
                        };
                        if intensity * 0.78 + (b - 0.5) * 0.35 > cutoff {
                            let phase = ((u * 48.0 + sky_t * 28.0 + (u * 19.0).sin() * 3.0)
                                .rem_euclid(32.0)) as u8;
                            pixel = 64 + phase;
                        }
                    }
                }

                // Cloud strata
                if sky_t > 0.22 && sky_t < 0.90 {
                    let c1 = (u * 4.6 + 0.3).sin() * 0.035 + (u * 12.1 + 1.1).cos() * 0.015;
                    let c2 = (u * 7.3 + 2.4).cos() * 0.028 + (u * 18.4 + 0.2).sin() * 0.010;
                    let in_a =
                        (sky_t - (0.48 + c1)).abs() < (0.068 - (u - 0.35).powi(2) * 0.05).max(0.0);
                    let in_b =
                        (sky_t - (0.68 + c2)).abs() < (0.058 - (u - 0.65).powi(2) * 0.04).max(0.0);
                    if in_a || in_b {
                        let edge = if in_a {
                            1.0 - ((sky_t - (0.48 + c1)).abs() / 0.068).clamp(0.0, 1.0)
                        } else {
                            1.0 - ((sky_t - (0.68 + c2)).abs() / 0.058).clamp(0.0, 1.0)
                        };
                        if edge + (b - 0.5) * 0.28 > 0.28 {
                            let phase = ((u * 28.0 + sky_t * 36.0 + (yf * 0.06).sin() * 2.5)
                                .rem_euclid(32.0)) as u8;
                            pixel = 32 + phase;
                        }
                    }
                }

                // Celestial disc & halo
                let dx = xf - sun_x;
                let dy = yf - sun_y;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist < sun_r * 2.8 {
                    let nr = dist / sun_r;
                    if nr < 0.96 {
                        let band = ((yf * 0.25 + b * 1.2) as usize) % 32;
                        let core = ((1.0 - nr) * 14.0) as usize;
                        pixel = 192 + ((band / 4 + core + 10) % 32) as u8;
                    } else if nr < 1.08 && b > (nr - 0.96) / 0.12 {
                        pixel = 192 + ((dist * 0.3) as u8 % 32);
                    } else {
                        let halo = ((2.8 - nr) / 1.8).clamp(0.0, 1.0).powf(2.0);
                        if halo * 0.85 > b {
                            pixel = 192 + (((nr * 14.0) as u8) % 32);
                        }
                    }
                }

                // Mountain / skyline silhouettes
                if y >= far_ridge[x] {
                    let depth = ((y - far_ridge[x]) as f32
                        / (horizon_y - far_ridge[x]).max(1) as f32)
                        .clamp(0.0, 1.0);
                    pixel = 224 + (depth * 4.0 + b * 0.8).clamp(0.0, 5.0) as u8;
                }
                if y >= mid_ridge[x] {
                    let depth = ((y - mid_ridge[x]) as f32
                        / (horizon_y - mid_ridge[x]).max(1) as f32)
                        .clamp(0.0, 1.0);
                    pixel = 224 + (5.0 + depth * 6.0 + b * 0.8).clamp(5.0, 11.0) as u8;

                    // Subtle glowing city windows on RainyNeon skyline
                    if preset == ScenePreset::RainyNeon && (x % 6 == 2) && (y % 8 == 3) {
                        let wh = hash2d(x as u32 / 6, y as u32 / 8);
                        if wh % 9 == 0 {
                            pixel = 192 + (wh % 32) as u8;
                        }
                    }
                }
                if y >= fore_ridge[x] {
                    let depth = ((y - fore_ridge[x]) as f32
                        / (horizon_y - fore_ridge[x]).max(1) as f32)
                        .clamp(0.0, 1.0);
                    pixel = 224 + (12.0 + depth * 3.0 + b * 0.5).clamp(12.0, 15.0) as u8;
                }

                buf[row_start + x] = pixel;
            }
        } else {
            let wy = (y - horizon_y) as f32;
            let water_h = (height - horizon_y).max(1) as f32;
            let v = (wy / water_h).clamp(0.0, 1.0);
            let persp = (1.0 / (v + 0.045)) * 18.0;

            for x in 0..width {
                let xf = x as f32;
                let u = xf / w_f;
                let b = bayer(x, y);

                let ripple = (persp * 2.2
                    + (u * 26.0 + persp * 0.12).sin() * 2.4
                    + (u * 53.0 - persp * 0.18).cos() * 1.4
                    + (b - 0.5) * 1.8)
                    .rem_euclid(64.0) as u8;
                let mut pixel = 128 + ripple;

                let half_width = (0.032 + v * 0.13) * w_f;
                let wave_sway = (persp * 0.75 + u * 18.0).sin() * (8.0 + v * 28.0);
                let dist = (xf - sun_x - wave_sway).abs();
                if dist < half_width {
                    let norm = 1.0 - dist / half_width;
                    let sparkle_band =
                        0.5 + 0.5 * (persp * 1.65 + (u * 40.0).sin() * 1.2).sin();
                    let threshold =
                        norm.powf(0.85) * (0.45 + 0.75 * sparkle_band) * (1.0 - v * 0.35);
                    if threshold > b * 0.85 {
                        let sun_phase = ((persp * 3.1 + dist * 0.08 + (b - 0.5) * 1.5)
                            .rem_euclid(32.0)) as u8;
                        pixel = 192 + sun_phase;
                    }
                }

                // Subtle vertical neon reflections in RainyNeon water
                if preset == ScenePreset::RainyNeon && (x % 14 == 4 || x % 14 == 5) {
                    let rh = hash2d(x as u32 / 14, 77);
                    if rh % 3 == 0 && (1.0 - v * 0.8) > b * 0.9 {
                        pixel = 192 + ((rh + y as u32) % 32) as u8;
                    }
                }

                if y < horizon_y + 18 && fore_ridge[x] < horizon_y {
                    let refl_fade = 1.0 - (y - horizon_y) as f32 / 18.0;
                    if refl_fade > b {
                        pixel = 224 + 13 + ((x + y) & 1) as u8;
                    }
                }

                buf[row_start + x] = pixel;
            }
        }
    }

    buf
}
