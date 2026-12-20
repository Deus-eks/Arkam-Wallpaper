use std::path::Path;

use crate::config::ScenePreset;

pub const SECS_PER_DAY: f32 = 86_400.0;

/// Returns a short phase name for the given seconds-since-midnight timestamp.
pub fn day_phase_label(secs: f32) -> &'static str {
    let h = secs.rem_euclid(SECS_PER_DAY) / 3600.0;
    if h < 4.5 {
        "Night"
    } else if h < 6.0 {
        "Pre-Dawn"
    } else if h < 8.0 {
        "Dawn"
    } else if h < 11.0 {
        "Morning"
    } else if h < 14.5 {
        "Noon"
    } else if h < 17.0 {
        "Afternoon"
    } else if h < 18.75 {
        "Sunset"
    } else if h < 20.5 {
        "Dusk"
    } else {
        "Night"
    }
}

/// Finds the surrounding timeline entries over `[0, 86400)` with midnight wrap-around,
/// mirroring `setTimeOfDayPalette()` in effectgames.com/demos/worlds/main.js.
fn timeline_bracket<T>(stops: &[(f32, T)], secs: f32, smooth: bool) -> (usize, usize, f32) {
    let n = stops.len();
    if n <= 1 {
        return (0, 0, 0.0);
    }
    let cur = secs.rem_euclid(SECS_PER_DAY);
    let after_idx = stops.iter().position(|(off, _)| *off > cur).unwrap_or(0);
    let before_idx = if after_idx == 0 { n - 1 } else { after_idx - 1 };

    let mut before_off = stops[before_idx].0;
    let mut after_off = stops[after_idx].0;
    if before_off > cur {
        before_off -= SECS_PER_DAY;
    }
    if after_off < cur {
        after_off += SECS_PER_DAY;
    }
    let span = after_off - before_off;
    if span <= 1e-4 {
        return (before_idx, after_idx, 0.0);
    }
    let t = ((cur - before_off) / span).clamp(0.0, 1.0);
    let eased = if smooth { t * t * (3.0 - 2.0 * t) } else { t };
    (before_idx, after_idx, eased)
}

#[derive(Clone, Copy)]
struct PresetTodFrame {
    sky: [Rgb; 6],
    clouds: [Rgb; 6],
    aurora: [Rgb; 6],
    water: [Rgb; 6],
    sun: [Rgb; 4],
    ridge: [Rgb; 4],
    star_color: Rgb,
    star_vis: f32,
}

impl PresetTodFrame {
    fn lerp(self, other: Self, t: f32) -> Self {
        let lerp6 = |a: [Rgb; 6], b: [Rgb; 6]| -> [Rgb; 6] {
            [
                a[0].lerp(b[0], t),
                a[1].lerp(b[1], t),
                a[2].lerp(b[2], t),
                a[3].lerp(b[3], t),
                a[4].lerp(b[4], t),
                a[5].lerp(b[5], t),
            ]
        };
        let lerp4 = |a: [Rgb; 4], b: [Rgb; 4]| -> [Rgb; 4] {
            [
                a[0].lerp(b[0], t),
                a[1].lerp(b[1], t),
                a[2].lerp(b[2], t),
                a[3].lerp(b[3], t),
            ]
        };
        Self {
            sky: lerp6(self.sky, other.sky),
            clouds: lerp6(self.clouds, other.clouds),
            aurora: lerp6(self.aurora, other.aurora),
            water: lerp6(self.water, other.water),
            sun: lerp4(self.sun, other.sun),
            ridge: lerp4(self.ridge, other.ridge),
            star_color: self.star_color.lerp(other.star_color, t),
            star_vis: self.star_vis + (other.star_vis - self.star_vis) * t,
        }
    }
}

const fn hr(h: f32) -> f32 {
    h * 3600.0
}

fn preset_tod_timeline(preset: ScenePreset) -> &'static [(f32, PresetTodFrame)] {
    match preset {
        ScenePreset::AuroraFjord => &AURORA_TOD,
        ScenePreset::SunsetMesa => &MESA_TOD,
        ScenePreset::RainyNeon => &NEON_TOD,
        ScenePreset::DuskLake | ScenePreset::CustomImage => &DUSK_LAKE_TOD,
    }
}

// Hand-crafted 24-hour keyframe palettes inspired by Mark Ferrari's Living Worlds.
const DUSK_LAKE_TOD: [(f32, PresetTodFrame); 8] = [
    (
        hr(0.0),
        PresetTodFrame {
            sky: [Rgb::new(4, 7, 18), Rgb::new(7, 12, 30), Rgb::new(11, 18, 42), Rgb::new(16, 26, 56), Rgb::new(22, 36, 68), Rgb::new(28, 46, 82)],
            clouds: [Rgb::new(12, 18, 36), Rgb::new(18, 28, 52), Rgb::new(28, 40, 68), Rgb::new(40, 56, 88), Rgb::new(26, 38, 66), Rgb::new(14, 22, 42)],
            aurora: [Rgb::new(8, 16, 36), Rgb::new(14, 34, 62), Rgb::new(24, 64, 92), Rgb::new(42, 98, 118), Rgb::new(34, 74, 102), Rgb::new(14, 24, 48)],
            water: [Rgb::new(4, 10, 24), Rgb::new(8, 18, 38), Rgb::new(14, 30, 58), Rgb::new(24, 48, 82), Rgb::new(34, 64, 96), Rgb::new(12, 24, 48)],
            sun: [Rgb::new(120, 146, 188), Rgb::new(178, 202, 232), Rgb::new(226, 238, 250), Rgb::new(164, 190, 224)],
            ridge: [Rgb::new(18, 24, 44), Rgb::new(12, 17, 34), Rgb::new(8, 11, 24), Rgb::new(4, 6, 15)],
            star_color: Rgb::new(238, 244, 255),
            star_vis: 1.0,
        },
    ),
    (
        hr(4.75),
        PresetTodFrame {
            sky: [Rgb::new(8, 12, 30), Rgb::new(18, 22, 50), Rgb::new(36, 32, 72), Rgb::new(66, 48, 88), Rgb::new(104, 66, 98), Rgb::new(138, 86, 102)],
            clouds: [Rgb::new(28, 28, 54), Rgb::new(48, 42, 74), Rgb::new(86, 60, 88), Rgb::new(128, 82, 98), Rgb::new(92, 62, 86), Rgb::new(42, 38, 66)],
            aurora: [Rgb::new(18, 24, 52), Rgb::new(32, 46, 78), Rgb::new(56, 78, 108), Rgb::new(92, 104, 126), Rgb::new(66, 68, 104), Rgb::new(28, 34, 64)],
            water: [Rgb::new(8, 16, 38), Rgb::new(16, 28, 58), Rgb::new(32, 46, 78), Rgb::new(58, 64, 92), Rgb::new(86, 72, 96), Rgb::new(24, 34, 62)],
            sun: [Rgb::new(146, 108, 124), Rgb::new(196, 138, 126), Rgb::new(238, 186, 152), Rgb::new(184, 126, 122)],
            ridge: [Rgb::new(34, 30, 56), Rgb::new(24, 22, 44), Rgb::new(16, 16, 32), Rgb::new(10, 10, 22)],
            star_color: Rgb::new(236, 232, 248),
            star_vis: 0.65,
        },
    ),
    (
        hr(6.25),
        PresetTodFrame {
            sky: [Rgb::new(28, 48, 98), Rgb::new(54, 72, 126), Rgb::new(108, 94, 136), Rgb::new(178, 118, 124), Rgb::new(232, 158, 118), Rgb::new(252, 206, 152)],
            clouds: [Rgb::new(124, 94, 118), Rgb::new(182, 124, 122), Rgb::new(234, 164, 134), Rgb::new(252, 212, 164), Rgb::new(222, 148, 128), Rgb::new(136, 104, 128)],
            aurora: [Rgb::new(54, 78, 126), Rgb::new(98, 118, 156), Rgb::new(158, 156, 178), Rgb::new(212, 182, 168), Rgb::new(168, 146, 166), Rgb::new(76, 98, 142)],
            water: [Rgb::new(22, 46, 86), Rgb::new(38, 72, 118), Rgb::new(72, 104, 142), Rgb::new(138, 128, 146), Rgb::new(212, 158, 126), Rgb::new(52, 82, 122)],
            sun: [Rgb::new(228, 144, 102), Rgb::new(250, 194, 126), Rgb::new(255, 242, 204), Rgb::new(244, 182, 118)],
            ridge: [Rgb::new(66, 62, 92), Rgb::new(48, 44, 72), Rgb::new(32, 30, 52), Rgb::new(20, 20, 36)],
            star_color: Rgb::new(248, 236, 224),
            star_vis: 0.12,
        },
    ),
    (
        hr(9.0),
        PresetTodFrame {
            sky: [Rgb::new(44, 104, 186), Rgb::new(66, 130, 206), Rgb::new(96, 158, 222), Rgb::new(132, 186, 236), Rgb::new(174, 212, 244), Rgb::new(218, 236, 250)],
            clouds: [Rgb::new(186, 206, 228), Rgb::new(218, 232, 244), Rgb::new(246, 248, 252), Rgb::new(252, 248, 240), Rgb::new(226, 236, 246), Rgb::new(192, 210, 230)],
            aurora: [Rgb::new(82, 146, 212), Rgb::new(112, 174, 228), Rgb::new(146, 198, 238), Rgb::new(174, 214, 244), Rgb::new(136, 190, 234), Rgb::new(96, 158, 218)],
            water: [Rgb::new(24, 76, 138), Rgb::new(36, 102, 166), Rgb::new(58, 134, 192), Rgb::new(96, 166, 212), Rgb::new(152, 202, 228), Rgb::new(42, 108, 172)],
            sun: [Rgb::new(252, 224, 154), Rgb::new(255, 242, 198), Rgb::new(255, 254, 236), Rgb::new(254, 238, 184)],
            ridge: [Rgb::new(84, 114, 148), Rgb::new(62, 88, 122), Rgb::new(42, 64, 92), Rgb::new(28, 44, 68)],
            star_color: Rgb::new(218, 236, 250),
            star_vis: 0.0,
        },
    ),
    (
        hr(13.0),
        PresetTodFrame {
            sky: [Rgb::new(32, 96, 192), Rgb::new(54, 126, 214), Rgb::new(86, 156, 230), Rgb::new(124, 188, 242), Rgb::new(168, 216, 250), Rgb::new(214, 238, 254)],
            clouds: [Rgb::new(202, 220, 238), Rgb::new(232, 242, 250), Rgb::new(254, 254, 255), Rgb::new(255, 252, 244), Rgb::new(238, 246, 252), Rgb::new(206, 222, 240)],
            aurora: [Rgb::new(72, 144, 220), Rgb::new(102, 174, 234), Rgb::new(138, 198, 244), Rgb::new(168, 216, 250), Rgb::new(128, 190, 238), Rgb::new(88, 158, 226)],
            water: [Rgb::new(18, 80, 152), Rgb::new(30, 108, 178), Rgb::new(52, 142, 206), Rgb::new(88, 176, 226), Rgb::new(144, 208, 238), Rgb::new(36, 114, 184)],
            sun: [Rgb::new(255, 234, 168), Rgb::new(255, 248, 212), Rgb::new(255, 255, 244), Rgb::new(255, 246, 204)],
            ridge: [Rgb::new(78, 114, 152), Rgb::new(56, 86, 122), Rgb::new(38, 62, 92), Rgb::new(24, 42, 66)],
            star_color: Rgb::new(214, 238, 254),
            star_vis: 0.0,
        },
    ),
    (
        hr(16.0),
        PresetTodFrame {
            sky: [Rgb::new(42, 86, 162), Rgb::new(68, 112, 182), Rgb::new(108, 138, 194), Rgb::new(158, 164, 192), Rgb::new(214, 188, 174), Rgb::new(246, 212, 168)],
            clouds: [Rgb::new(178, 178, 202), Rgb::new(218, 198, 198), Rgb::new(248, 226, 200), Rgb::new(255, 238, 206), Rgb::new(232, 208, 194), Rgb::new(186, 180, 198)],
            aurora: [Rgb::new(76, 120, 182), Rgb::new(112, 144, 196), Rgb::new(158, 168, 202), Rgb::new(196, 184, 192), Rgb::new(152, 156, 192), Rgb::new(92, 130, 186)],
            water: [Rgb::new(22, 62, 118), Rgb::new(38, 86, 142), Rgb::new(68, 114, 164), Rgb::new(118, 144, 176), Rgb::new(186, 174, 164), Rgb::new(46, 92, 144)],
            sun: [Rgb::new(250, 202, 124), Rgb::new(255, 228, 162), Rgb::new(255, 248, 218), Rgb::new(252, 218, 146)],
            ridge: [Rgb::new(76, 86, 118), Rgb::new(56, 64, 94), Rgb::new(38, 44, 68), Rgb::new(24, 30, 48)],
            star_color: Rgb::new(246, 212, 168),
            star_vis: 0.0,
        },
    ),
    (
        hr(18.25),
        PresetTodFrame {
            sky: [Rgb::new(18, 22, 56), Rgb::new(36, 36, 88), Rgb::new(78, 48, 112), Rgb::new(138, 72, 114), Rgb::new(198, 106, 98), Rgb::new(242, 156, 94)],
            clouds: [Rgb::new(54, 46, 90), Rgb::new(102, 66, 110), Rgb::new(172, 98, 114), Rgb::new(234, 146, 112), Rgb::new(248, 182, 128), Rgb::new(112, 70, 108)],
            aurora: [Rgb::new(22, 34, 72), Rgb::new(34, 74, 108), Rgb::new(56, 128, 136), Rgb::new(98, 168, 152), Rgb::new(68, 118, 142), Rgb::new(32, 46, 88)],
            water: [Rgb::new(10, 22, 52), Rgb::new(18, 38, 76), Rgb::new(34, 64, 110), Rgb::new(72, 98, 132), Rgb::new(124, 108, 126), Rgb::new(26, 46, 84)],
            sun: [Rgb::new(192, 98, 78), Rgb::new(238, 154, 88), Rgb::new(255, 236, 182), Rgb::new(234, 148, 86)],
            ridge: [Rgb::new(52, 42, 76), Rgb::new(36, 30, 58), Rgb::new(22, 20, 42), Rgb::new(12, 12, 28)],
            star_color: Rgb::new(244, 236, 224),
            star_vis: 0.25,
        },
    ),
    (
        hr(20.25),
        PresetTodFrame {
            sky: [Rgb::new(7, 11, 28), Rgb::new(12, 18, 46), Rgb::new(22, 26, 62), Rgb::new(36, 36, 82), Rgb::new(54, 46, 94), Rgb::new(74, 58, 104)],
            clouds: [Rgb::new(20, 26, 52), Rgb::new(34, 38, 72), Rgb::new(56, 52, 90), Rgb::new(82, 66, 104), Rgb::new(52, 48, 84), Rgb::new(26, 30, 58)],
            aurora: [Rgb::new(12, 22, 48), Rgb::new(20, 46, 78), Rgb::new(34, 86, 112), Rgb::new(62, 132, 138), Rgb::new(48, 96, 122), Rgb::new(20, 32, 62)],
            water: [Rgb::new(6, 14, 34), Rgb::new(12, 24, 52), Rgb::new(20, 38, 74), Rgb::new(34, 58, 96), Rgb::new(56, 66, 104), Rgb::new(16, 30, 62)],
            sun: [Rgb::new(128, 132, 174), Rgb::new(178, 186, 220), Rgb::new(228, 232, 248), Rgb::new(162, 172, 212)],
            ridge: [Rgb::new(24, 28, 52), Rgb::new(16, 20, 40), Rgb::new(11, 14, 28), Rgb::new(6, 8, 18)],
            star_color: Rgb::new(238, 242, 255),
            star_vis: 0.85,
        },
    ),
];

const AURORA_TOD: [(f32, PresetTodFrame); 8] = [
    (
        hr(0.0),
        PresetTodFrame {
            sky: [Rgb::new(4, 8, 18), Rgb::new(7, 15, 32), Rgb::new(10, 26, 48), Rgb::new(14, 40, 62), Rgb::new(20, 56, 76), Rgb::new(30, 74, 90)],
            clouds: [Rgb::new(10, 24, 44), Rgb::new(16, 44, 68), Rgb::new(24, 80, 90), Rgb::new(40, 118, 112), Rgb::new(26, 64, 84), Rgb::new(14, 32, 54)],
            aurora: [Rgb::new(10, 24, 44), Rgb::new(20, 78, 86), Rgb::new(40, 168, 128), Rgb::new(84, 238, 168), Rgb::new(118, 248, 204), Rgb::new(86, 132, 212)],
            water: [Rgb::new(4, 12, 26), Rgb::new(8, 22, 40), Rgb::new(14, 42, 62), Rgb::new(24, 82, 92), Rgb::new(48, 136, 118), Rgb::new(18, 40, 66)],
            sun: [Rgb::new(56, 108, 144), Rgb::new(112, 162, 198), Rgb::new(218, 242, 252), Rgb::new(138, 184, 214)],
            ridge: [Rgb::new(16, 30, 48), Rgb::new(10, 22, 38), Rgb::new(6, 14, 26), Rgb::new(4, 9, 18)],
            star_color: Rgb::new(224, 246, 255),
            star_vis: 1.0,
        },
    ),
    (
        hr(4.75),
        PresetTodFrame {
            sky: [Rgb::new(8, 14, 30), Rgb::new(14, 26, 48), Rgb::new(24, 44, 70), Rgb::new(42, 64, 88), Rgb::new(74, 84, 106), Rgb::new(118, 102, 118)],
            clouds: [Rgb::new(22, 38, 62), Rgb::new(36, 62, 86), Rgb::new(62, 96, 112), Rgb::new(98, 128, 134), Rgb::new(72, 86, 110), Rgb::new(34, 48, 76)],
            aurora: [Rgb::new(16, 36, 62), Rgb::new(28, 86, 104), Rgb::new(52, 152, 142), Rgb::new(88, 204, 174), Rgb::new(104, 178, 198), Rgb::new(64, 96, 156)],
            water: [Rgb::new(8, 20, 40), Rgb::new(14, 36, 60), Rgb::new(24, 60, 84), Rgb::new(44, 92, 108), Rgb::new(74, 118, 126), Rgb::new(28, 52, 78)],
            sun: [Rgb::new(112, 138, 168), Rgb::new(168, 188, 208), Rgb::new(228, 236, 246), Rgb::new(152, 176, 198)],
            ridge: [Rgb::new(28, 42, 64), Rgb::new(20, 32, 52), Rgb::new(13, 22, 38), Rgb::new(8, 14, 26)],
            star_color: Rgb::new(224, 240, 255),
            star_vis: 0.6,
        },
    ),
    (
        hr(6.5),
        PresetTodFrame {
            sky: [Rgb::new(26, 58, 96), Rgb::new(44, 82, 124), Rgb::new(78, 112, 148), Rgb::new(126, 142, 164), Rgb::new(186, 168, 168), Rgb::new(236, 198, 176)],
            clouds: [Rgb::new(112, 132, 158), Rgb::new(156, 166, 184), Rgb::new(208, 198, 196), Rgb::new(244, 222, 204), Rgb::new(196, 186, 190), Rgb::new(128, 142, 168)],
            aurora: [Rgb::new(44, 94, 134), Rgb::new(72, 138, 166), Rgb::new(108, 178, 188), Rgb::new(154, 206, 204), Rgb::new(128, 178, 194), Rgb::new(76, 124, 162)],
            water: [Rgb::new(20, 56, 92), Rgb::new(34, 84, 122), Rgb::new(56, 118, 152), Rgb::new(98, 148, 172), Rgb::new(164, 178, 182), Rgb::new(48, 98, 134)],
            sun: [Rgb::new(212, 178, 158), Rgb::new(240, 214, 186), Rgb::new(254, 246, 230), Rgb::new(232, 208, 182)],
            ridge: [Rgb::new(62, 82, 108), Rgb::new(46, 62, 88), Rgb::new(30, 44, 66), Rgb::new(18, 28, 46)],
            star_color: Rgb::new(236, 244, 250),
            star_vis: 0.08,
        },
    ),
    (
        hr(9.5),
        PresetTodFrame {
            sky: [Rgb::new(36, 96, 158), Rgb::new(58, 124, 182), Rgb::new(88, 154, 204), Rgb::new(126, 186, 222), Rgb::new(168, 214, 236), Rgb::new(212, 238, 248)],
            clouds: [Rgb::new(184, 210, 228), Rgb::new(216, 234, 244), Rgb::new(244, 250, 252), Rgb::new(250, 252, 250), Rgb::new(226, 238, 246), Rgb::new(190, 214, 232)],
            aurora: [Rgb::new(64, 144, 186), Rgb::new(94, 178, 204), Rgb::new(132, 208, 218), Rgb::new(164, 226, 232), Rgb::new(126, 198, 214), Rgb::new(82, 158, 194)],
            water: [Rgb::new(18, 76, 118), Rgb::new(28, 106, 148), Rgb::new(44, 142, 174), Rgb::new(78, 178, 198), Rgb::new(134, 212, 224), Rgb::new(34, 114, 154)],
            sun: [Rgb::new(228, 242, 250), Rgb::new(244, 250, 254), Rgb::new(255, 255, 252), Rgb::new(240, 248, 252)],
            ridge: [Rgb::new(68, 106, 134), Rgb::new(50, 82, 108), Rgb::new(34, 58, 82), Rgb::new(20, 38, 58)],
            star_color: Rgb::new(212, 238, 248),
            star_vis: 0.0,
        },
    ),
    (
        hr(13.0),
        PresetTodFrame {
            sky: [Rgb::new(28, 92, 164), Rgb::new(50, 122, 190), Rgb::new(82, 156, 214), Rgb::new(120, 190, 232), Rgb::new(164, 218, 244), Rgb::new(210, 240, 252)],
            clouds: [Rgb::new(196, 220, 236), Rgb::new(228, 242, 250), Rgb::new(252, 255, 255), Rgb::new(254, 254, 250), Rgb::new(236, 246, 252), Rgb::new(202, 224, 238)],
            aurora: [Rgb::new(58, 142, 192), Rgb::new(88, 178, 210), Rgb::new(126, 212, 224), Rgb::new(158, 230, 236), Rgb::new(120, 200, 220), Rgb::new(76, 158, 200)],
            water: [Rgb::new(14, 78, 126), Rgb::new(24, 110, 156), Rgb::new(40, 148, 182), Rgb::new(74, 186, 206), Rgb::new(132, 218, 228), Rgb::new(30, 118, 162)],
            sun: [Rgb::new(238, 246, 252), Rgb::new(250, 254, 255), Rgb::new(255, 255, 254), Rgb::new(246, 252, 254)],
            ridge: [Rgb::new(62, 102, 134), Rgb::new(44, 78, 106), Rgb::new(30, 56, 80), Rgb::new(18, 36, 56)],
            star_color: Rgb::new(210, 240, 252),
            star_vis: 0.0,
        },
    ),
    (
        hr(16.0),
        PresetTodFrame {
            sky: [Rgb::new(28, 72, 124), Rgb::new(48, 98, 152), Rgb::new(80, 126, 172), Rgb::new(122, 154, 186), Rgb::new(172, 178, 192), Rgb::new(218, 198, 188)],
            clouds: [Rgb::new(156, 176, 198), Rgb::new(192, 198, 212), Rgb::new(228, 222, 216), Rgb::new(244, 228, 212), Rgb::new(208, 202, 208), Rgb::new(164, 180, 198)],
            aurora: [Rgb::new(48, 114, 150), Rgb::new(72, 156, 174), Rgb::new(104, 194, 192), Rgb::new(146, 218, 206), Rgb::new(112, 178, 194), Rgb::new(64, 132, 166)],
            water: [Rgb::new(14, 56, 94), Rgb::new(26, 84, 122), Rgb::new(46, 116, 148), Rgb::new(84, 152, 172), Rgb::new(138, 178, 186), Rgb::new(34, 92, 128)],
            sun: [Rgb::new(214, 206, 196), Rgb::new(242, 232, 214), Rgb::new(255, 250, 238), Rgb::new(236, 224, 206)],
            ridge: [Rgb::new(54, 80, 108), Rgb::new(38, 60, 86), Rgb::new(26, 42, 64), Rgb::new(16, 28, 44)],
            star_color: Rgb::new(226, 240, 252),
            star_vis: 0.0,
        },
    ),
    (
        hr(18.5),
        PresetTodFrame {
            sky: [Rgb::new(10, 24, 52), Rgb::new(18, 38, 72), Rgb::new(32, 54, 88), Rgb::new(64, 76, 106), Rgb::new(118, 96, 116), Rgb::new(172, 118, 118)],
            clouds: [Rgb::new(26, 44, 74), Rgb::new(48, 74, 98), Rgb::new(84, 112, 122), Rgb::new(138, 132, 132), Rgb::new(102, 88, 112), Rgb::new(42, 54, 84)],
            aurora: [Rgb::new(14, 34, 62), Rgb::new(24, 84, 102), Rgb::new(46, 166, 138), Rgb::new(86, 226, 174), Rgb::new(108, 206, 206), Rgb::new(78, 112, 186)],
            water: [Rgb::new(8, 22, 46), Rgb::new(14, 42, 68), Rgb::new(26, 74, 94), Rgb::new(52, 112, 122), Rgb::new(88, 128, 134), Rgb::new(24, 54, 82)],
            sun: [Rgb::new(152, 138, 158), Rgb::new(204, 176, 176), Rgb::new(246, 232, 222), Rgb::new(184, 164, 174)],
            ridge: [Rgb::new(32, 44, 68), Rgb::new(22, 32, 52), Rgb::new(14, 22, 38), Rgb::new(8, 14, 26)],
            star_color: Rgb::new(226, 244, 255),
            star_vis: 0.45,
        },
    ),
    (
        hr(20.5),
        PresetTodFrame {
            sky: [Rgb::new(6, 12, 28), Rgb::new(10, 22, 44), Rgb::new(14, 34, 60), Rgb::new(20, 50, 74), Rgb::new(28, 66, 88), Rgb::new(38, 84, 100)],
            clouds: [Rgb::new(14, 28, 52), Rgb::new(22, 50, 76), Rgb::new(32, 88, 98), Rgb::new(48, 126, 120), Rgb::new(30, 70, 90), Rgb::new(16, 36, 62)],
            aurora: [Rgb::new(12, 26, 48), Rgb::new(22, 78, 88), Rgb::new(38, 162, 126), Rgb::new(78, 234, 164), Rgb::new(120, 246, 200), Rgb::new(98, 122, 210)],
            water: [Rgb::new(6, 16, 32), Rgb::new(10, 28, 48), Rgb::new(16, 48, 70), Rgb::new(26, 86, 98), Rgb::new(52, 142, 124), Rgb::new(20, 44, 72)],
            sun: [Rgb::new(62, 106, 142), Rgb::new(118, 164, 198), Rgb::new(224, 242, 252), Rgb::new(138, 182, 212)],
            ridge: [Rgb::new(20, 36, 56), Rgb::new(13, 26, 44), Rgb::new(8, 18, 32), Rgb::new(5, 11, 22)],
            star_color: Rgb::new(226, 246, 255),
            star_vis: 0.9,
        },
    ),
];

const MESA_TOD: [(f32, PresetTodFrame); 8] = [
    (
        hr(0.0),
        PresetTodFrame {
            sky: [Rgb::new(10, 7, 22), Rgb::new(18, 12, 34), Rgb::new(28, 18, 46), Rgb::new(40, 24, 54), Rgb::new(54, 30, 58), Rgb::new(68, 38, 62)],
            clouds: [Rgb::new(28, 18, 40), Rgb::new(44, 26, 50), Rgb::new(64, 36, 58), Rgb::new(86, 48, 68), Rgb::new(56, 32, 54), Rgb::new(34, 22, 44)],
            aurora: [Rgb::new(24, 16, 38), Rgb::new(42, 26, 54), Rgb::new(66, 38, 68), Rgb::new(92, 54, 78), Rgb::new(62, 36, 62), Rgb::new(30, 20, 44)],
            water: [Rgb::new(10, 8, 18), Rgb::new(18, 14, 28), Rgb::new(30, 20, 38), Rgb::new(46, 28, 48), Rgb::new(64, 38, 56), Rgb::new(22, 16, 32)],
            sun: [Rgb::new(146, 124, 152), Rgb::new(196, 174, 198), Rgb::new(242, 228, 242), Rgb::new(182, 158, 186)],
            ridge: [Rgb::new(38, 20, 34), Rgb::new(26, 14, 24), Rgb::new(16, 9, 18), Rgb::new(9, 5, 12)],
            star_color: Rgb::new(255, 236, 212),
            star_vis: 1.0,
        },
    ),
    (
        hr(5.0),
        PresetTodFrame {
            sky: [Rgb::new(22, 14, 42), Rgb::new(48, 24, 58), Rgb::new(92, 42, 68), Rgb::new(142, 68, 72), Rgb::new(192, 102, 72), Rgb::new(232, 146, 86)],
            clouds: [Rgb::new(58, 32, 58), Rgb::new(106, 52, 68), Rgb::new(168, 84, 74), Rgb::new(226, 134, 88), Rgb::new(178, 96, 78), Rgb::new(82, 46, 68)],
            aurora: [Rgb::new(54, 28, 58), Rgb::new(96, 48, 72), Rgb::new(148, 82, 78), Rgb::new(196, 118, 88), Rgb::new(142, 76, 76), Rgb::new(68, 38, 64)],
            water: [Rgb::new(22, 16, 32), Rgb::new(44, 26, 44), Rgb::new(82, 44, 52), Rgb::new(134, 72, 62), Rgb::new(186, 108, 74), Rgb::new(56, 32, 48)],
            sun: [Rgb::new(198, 106, 74), Rgb::new(238, 158, 92), Rgb::new(255, 224, 162), Rgb::new(226, 142, 86)],
            ridge: [Rgb::new(72, 34, 44), Rgb::new(52, 24, 34), Rgb::new(34, 16, 26), Rgb::new(18, 9, 16)],
            star_color: Rgb::new(255, 232, 206),
            star_vis: 0.45,
        },
    ),
    (
        hr(7.0),
        PresetTodFrame {
            sky: [Rgb::new(46, 84, 148), Rgb::new(78, 114, 168), Rgb::new(124, 144, 178), Rgb::new(176, 168, 172), Rgb::new(224, 192, 152), Rgb::new(250, 218, 148)],
            clouds: [Rgb::new(172, 152, 158), Rgb::new(212, 178, 164), Rgb::new(244, 212, 176), Rgb::new(254, 232, 194), Rgb::new(226, 192, 168), Rgb::new(182, 158, 162)],
            aurora: [Rgb::new(98, 124, 168), Rgb::new(142, 152, 178), Rgb::new(188, 178, 176), Rgb::new(224, 198, 166), Rgb::new(176, 164, 172), Rgb::new(112, 134, 170)],
            water: [Rgb::new(48, 64, 96), Rgb::new(82, 86, 112), Rgb::new(128, 108, 118), Rgb::new(178, 134, 118), Rgb::new(222, 168, 124), Rgb::new(94, 94, 114)],
            sun: [Rgb::new(244, 194, 118), Rgb::new(254, 226, 158), Rgb::new(255, 250, 218), Rgb::new(248, 214, 142)],
            ridge: [Rgb::new(132, 78, 56), Rgb::new(102, 58, 44), Rgb::new(72, 42, 34), Rgb::new(46, 26, 22)],
            star_color: Rgb::new(250, 224, 186),
            star_vis: 0.0,
        },
    ),
    (
        hr(12.5),
        PresetTodFrame {
            sky: [Rgb::new(42, 106, 188), Rgb::new(72, 136, 210), Rgb::new(112, 166, 226), Rgb::new(158, 196, 236), Rgb::new(204, 222, 240), Rgb::new(242, 236, 216)],
            clouds: [Rgb::new(212, 218, 226), Rgb::new(236, 238, 240), Rgb::new(255, 252, 244), Rgb::new(255, 246, 228), Rgb::new(240, 236, 232), Rgb::new(216, 220, 226)],
            aurora: [Rgb::new(92, 148, 214), Rgb::new(132, 178, 228), Rgb::new(172, 204, 236), Rgb::new(206, 220, 236), Rgb::new(164, 196, 230), Rgb::new(110, 160, 218)],
            water: [Rgb::new(56, 86, 128), Rgb::new(86, 114, 148), Rgb::new(124, 142, 164), Rgb::new(168, 168, 172), Rgb::new(212, 192, 164), Rgb::new(98, 124, 152)],
            sun: [Rgb::new(252, 226, 156), Rgb::new(255, 244, 198), Rgb::new(255, 255, 238), Rgb::new(255, 238, 184)],
            ridge: [Rgb::new(162, 98, 64), Rgb::new(128, 74, 50), Rgb::new(94, 52, 36), Rgb::new(62, 34, 26)],
            star_color: Rgb::new(242, 236, 216),
            star_vis: 0.0,
        },
    ),
    (
        hr(16.0),
        PresetTodFrame {
            sky: [Rgb::new(58, 76, 128), Rgb::new(98, 92, 134), Rgb::new(148, 108, 128), Rgb::new(196, 132, 112), Rgb::new(234, 164, 102), Rgb::new(252, 202, 124)],
            clouds: [Rgb::new(164, 128, 128), Rgb::new(208, 152, 124), Rgb::new(244, 188, 134), Rgb::new(255, 218, 156), Rgb::new(228, 172, 128), Rgb::new(176, 134, 124)],
            aurora: [Rgb::new(112, 104, 136), Rgb::new(158, 122, 128), Rgb::new(204, 152, 122), Rgb::new(238, 186, 128), Rgb::new(192, 144, 126), Rgb::new(128, 114, 132)],
            water: [Rgb::new(58, 52, 74), Rgb::new(96, 72, 82), Rgb::new(144, 96, 84), Rgb::new(192, 132, 92), Rgb::new(232, 168, 112), Rgb::new(108, 78, 84)],
            sun: [Rgb::new(238, 168, 92), Rgb::new(254, 208, 128), Rgb::new(255, 244, 198), Rgb::new(248, 196, 114)],
            ridge: [Rgb::new(136, 68, 48), Rgb::new(104, 50, 38), Rgb::new(72, 34, 28), Rgb::new(44, 20, 18)],
            star_color: Rgb::new(255, 226, 188),
            star_vis: 0.0,
        },
    ),
    (
        hr(18.0),
        PresetTodFrame {
            sky: [Rgb::new(24, 12, 32), Rgb::new(62, 22, 46), Rgb::new(122, 38, 52), Rgb::new(184, 68, 48), Rgb::new(228, 118, 52), Rgb::new(248, 178, 78)],
            clouds: [Rgb::new(72, 28, 44), Rgb::new(128, 48, 48), Rgb::new(196, 86, 46), Rgb::new(244, 146, 68), Rgb::new(252, 194, 108), Rgb::new(136, 54, 48)],
            aurora: [Rgb::new(92, 32, 48), Rgb::new(152, 58, 52), Rgb::new(214, 106, 58), Rgb::new(244, 162, 82), Rgb::new(196, 88, 54), Rgb::new(118, 44, 50)],
            water: [Rgb::new(28, 14, 24), Rgb::new(54, 20, 30), Rgb::new(98, 34, 34), Rgb::new(146, 58, 38), Rgb::new(194, 96, 48), Rgb::new(226, 134, 64)],
            sun: [Rgb::new(186, 72, 44), Rgb::new(232, 126, 56), Rgb::new(255, 236, 176), Rgb::new(214, 102, 52)],
            ridge: [Rgb::new(92, 34, 34), Rgb::new(68, 24, 28), Rgb::new(42, 16, 22), Rgb::new(24, 10, 16)],
            star_color: Rgb::new(255, 230, 196),
            star_vis: 0.25,
        },
    ),
    (
        hr(19.75),
        PresetTodFrame {
            sky: [Rgb::new(16, 10, 30), Rgb::new(34, 18, 46), Rgb::new(62, 28, 58), Rgb::new(96, 42, 62), Rgb::new(132, 58, 60), Rgb::new(158, 76, 62)],
            clouds: [Rgb::new(44, 22, 46), Rgb::new(76, 36, 56), Rgb::new(116, 54, 62), Rgb::new(154, 78, 68), Rgb::new(98, 46, 58), Rgb::new(54, 28, 48)],
            aurora: [Rgb::new(48, 24, 48), Rgb::new(82, 38, 60), Rgb::new(124, 60, 68), Rgb::new(156, 86, 74), Rgb::new(108, 50, 62), Rgb::new(58, 28, 50)],
            water: [Rgb::new(18, 12, 24), Rgb::new(34, 18, 34), Rgb::new(58, 28, 42), Rgb::new(88, 42, 48), Rgb::new(124, 62, 56), Rgb::new(44, 24, 38)],
            sun: [Rgb::new(158, 86, 84), Rgb::new(204, 128, 102), Rgb::new(244, 198, 158), Rgb::new(186, 114, 96)],
            ridge: [Rgb::new(58, 26, 36), Rgb::new(42, 18, 28), Rgb::new(26, 12, 20), Rgb::new(14, 7, 14)],
            star_color: Rgb::new(255, 234, 206),
            star_vis: 0.72,
        },
    ),
    (
        hr(21.5),
        PresetTodFrame {
            sky: [Rgb::new(12, 8, 24), Rgb::new(22, 14, 38), Rgb::new(34, 20, 50), Rgb::new(48, 28, 58), Rgb::new(66, 36, 62), Rgb::new(84, 46, 66)],
            clouds: [Rgb::new(32, 20, 44), Rgb::new(50, 30, 54), Rgb::new(72, 40, 62), Rgb::new(98, 54, 70), Rgb::new(64, 36, 56), Rgb::new(38, 24, 46)],
            aurora: [Rgb::new(28, 18, 42), Rgb::new(48, 30, 58), Rgb::new(74, 44, 72), Rgb::new(102, 60, 82), Rgb::new(68, 40, 66), Rgb::new(34, 22, 48)],
            water: [Rgb::new(12, 9, 20), Rgb::new(22, 16, 32), Rgb::new(36, 24, 44), Rgb::new(54, 34, 54), Rgb::new(74, 44, 60), Rgb::new(26, 18, 36)],
            sun: [Rgb::new(148, 120, 146), Rgb::new(196, 168, 190), Rgb::new(242, 226, 238), Rgb::new(182, 152, 178)],
            ridge: [Rgb::new(42, 22, 36), Rgb::new(30, 16, 26), Rgb::new(18, 10, 20), Rgb::new(10, 6, 14)],
            star_color: Rgb::new(255, 236, 212),
            star_vis: 0.95,
        },
    ),
];

const NEON_TOD: [(f32, PresetTodFrame); 8] = [
    (
        hr(0.0),
        PresetTodFrame {
            sky: [Rgb::new(6, 8, 16), Rgb::new(12, 16, 30), Rgb::new(18, 22, 44), Rgb::new(28, 28, 58), Rgb::new(44, 32, 70), Rgb::new(64, 38, 82)],
            clouds: [Rgb::new(16, 22, 40), Rgb::new(26, 36, 62), Rgb::new(42, 48, 84), Rgb::new(76, 52, 104), Rgb::new(112, 60, 118), Rgb::new(26, 32, 56)],
            aurora: [Rgb::new(14, 24, 44), Rgb::new(20, 66, 94), Rgb::new(36, 128, 156), Rgb::new(78, 188, 204), Rgb::new(186, 88, 168), Rgb::new(116, 58, 134)],
            water: [Rgb::new(6, 10, 20), Rgb::new(12, 20, 38), Rgb::new(22, 50, 76), Rgb::new(42, 112, 138), Rgb::new(118, 50, 108), Rgb::new(158, 60, 118)],
            sun: [Rgb::new(92, 60, 124), Rgb::new(218, 98, 156), Rgb::new(122, 214, 232), Rgb::new(236, 184, 228)],
            ridge: [Rgb::new(28, 24, 46), Rgb::new(19, 17, 34), Rgb::new(12, 12, 24), Rgb::new(7, 8, 16)],
            star_color: Rgb::new(190, 232, 255),
            star_vis: 1.0,
        },
    ),
    (
        hr(5.0),
        PresetTodFrame {
            sky: [Rgb::new(14, 18, 36), Rgb::new(24, 30, 56), Rgb::new(42, 42, 78), Rgb::new(70, 54, 96), Rgb::new(108, 68, 112), Rgb::new(148, 88, 124)],
            clouds: [Rgb::new(30, 36, 62), Rgb::new(48, 54, 86), Rgb::new(78, 68, 106), Rgb::new(124, 82, 120), Rgb::new(148, 96, 128), Rgb::new(56, 52, 88)],
            aurora: [Rgb::new(24, 38, 66), Rgb::new(38, 82, 112), Rgb::new(66, 136, 162), Rgb::new(112, 178, 196), Rgb::new(178, 104, 168), Rgb::new(118, 76, 138)],
            water: [Rgb::new(14, 20, 38), Rgb::new(26, 36, 62), Rgb::new(46, 66, 98), Rgb::new(82, 116, 142), Rgb::new(138, 78, 124), Rgb::new(166, 88, 132)],
            sun: [Rgb::new(126, 86, 144), Rgb::new(224, 126, 168), Rgb::new(152, 212, 232), Rgb::new(240, 194, 224)],
            ridge: [Rgb::new(40, 36, 62), Rgb::new(28, 26, 46), Rgb::new(18, 18, 34), Rgb::new(10, 12, 24)],
            star_color: Rgb::new(208, 234, 255),
            star_vis: 0.45,
        },
    ),
    (
        hr(7.5),
        PresetTodFrame {
            sky: [Rgb::new(54, 78, 116), Rgb::new(76, 102, 138), Rgb::new(106, 126, 158), Rgb::new(138, 148, 176), Rgb::new(174, 172, 190), Rgb::new(208, 194, 202)],
            clouds: [Rgb::new(138, 150, 174), Rgb::new(168, 176, 196), Rgb::new(198, 198, 214), Rgb::new(222, 208, 218), Rgb::new(194, 188, 206), Rgb::new(148, 156, 180)],
            aurora: [Rgb::new(72, 114, 152), Rgb::new(98, 148, 182), Rgb::new(126, 178, 202), Rgb::new(162, 198, 214), Rgb::new(198, 156, 198), Rgb::new(146, 132, 178)],
            water: [Rgb::new(38, 56, 86), Rgb::new(56, 80, 114), Rgb::new(82, 114, 146), Rgb::new(112, 148, 174), Rgb::new(162, 118, 156), Rgb::new(186, 128, 162)],
            sun: [Rgb::new(168, 138, 182), Rgb::new(228, 162, 192), Rgb::new(196, 232, 244), Rgb::new(242, 218, 234)],
            ridge: [Rgb::new(66, 72, 98), Rgb::new(48, 54, 78), Rgb::new(32, 38, 58), Rgb::new(20, 24, 38)],
            star_color: Rgb::new(208, 224, 242),
            star_vis: 0.0,
        },
    ),
    (
        hr(12.5),
        PresetTodFrame {
            sky: [Rgb::new(68, 98, 138), Rgb::new(92, 124, 162), Rgb::new(122, 150, 184), Rgb::new(154, 174, 202), Rgb::new(188, 198, 218), Rgb::new(218, 222, 232)],
            clouds: [Rgb::new(168, 180, 198), Rgb::new(196, 206, 218), Rgb::new(224, 228, 236), Rgb::new(238, 236, 240), Rgb::new(214, 218, 228), Rgb::new(178, 188, 204)],
            aurora: [Rgb::new(88, 132, 172), Rgb::new(112, 164, 198), Rgb::new(138, 192, 216), Rgb::new(172, 210, 226), Rgb::new(206, 172, 208), Rgb::new(158, 148, 188)],
            water: [Rgb::new(46, 70, 102), Rgb::new(66, 98, 132), Rgb::new(92, 134, 164), Rgb::new(122, 168, 190), Rgb::new(176, 136, 168), Rgb::new(198, 148, 176)],
            sun: [Rgb::new(184, 158, 194), Rgb::new(232, 178, 202), Rgb::new(218, 242, 250), Rgb::new(246, 228, 240)],
            ridge: [Rgb::new(78, 86, 112), Rgb::new(58, 66, 90), Rgb::new(40, 46, 68), Rgb::new(26, 30, 46)],
            star_color: Rgb::new(218, 222, 232),
            star_vis: 0.0,
        },
    ),
    (
        hr(16.0),
        PresetTodFrame {
            sky: [Rgb::new(44, 58, 98), Rgb::new(66, 74, 118), Rgb::new(98, 88, 138), Rgb::new(138, 104, 152), Rgb::new(182, 122, 158), Rgb::new(214, 142, 156)],
            clouds: [Rgb::new(104, 102, 138), Rgb::new(142, 122, 154), Rgb::new(182, 144, 166), Rgb::new(212, 164, 174), Rgb::new(168, 132, 158), Rgb::new(116, 108, 142)],
            aurora: [Rgb::new(58, 86, 128), Rgb::new(82, 124, 162), Rgb::new(112, 162, 188), Rgb::new(152, 190, 206), Rgb::new(208, 128, 178), Rgb::new(148, 98, 156)],
            water: [Rgb::new(32, 42, 72), Rgb::new(48, 62, 98), Rgb::new(74, 94, 132), Rgb::new(108, 134, 162), Rgb::new(168, 98, 142), Rgb::new(196, 112, 148)],
            sun: [Rgb::new(166, 112, 164), Rgb::new(236, 144, 176), Rgb::new(188, 224, 240), Rgb::new(244, 204, 224)],
            ridge: [Rgb::new(58, 56, 84), Rgb::new(42, 40, 64), Rgb::new(28, 28, 48), Rgb::new(18, 18, 32)],
            star_color: Rgb::new(224, 228, 250),
            star_vis: 0.0,
        },
    ),
    (
        hr(18.5),
        PresetTodFrame {
            sky: [Rgb::new(16, 16, 38), Rgb::new(28, 24, 58), Rgb::new(48, 32, 78), Rgb::new(78, 42, 96), Rgb::new(116, 54, 112), Rgb::new(148, 68, 118)],
            clouds: [Rgb::new(32, 30, 60), Rgb::new(54, 42, 82), Rgb::new(88, 56, 102), Rgb::new(136, 70, 118), Rgb::new(168, 82, 128), Rgb::new(58, 44, 84)],
            aurora: [Rgb::new(24, 34, 64), Rgb::new(36, 78, 112), Rgb::new(56, 138, 166), Rgb::new(102, 188, 202), Rgb::new(208, 92, 172), Rgb::new(136, 68, 144)],
            water: [Rgb::new(12, 16, 34), Rgb::new(22, 32, 58), Rgb::new(38, 66, 98), Rgb::new(66, 124, 148), Rgb::new(152, 68, 124), Rgb::new(192, 76, 132)],
            sun: [Rgb::new(132, 76, 142), Rgb::new(234, 112, 164), Rgb::new(144, 214, 232), Rgb::new(242, 192, 224)],
            ridge: [Rgb::new(40, 32, 58), Rgb::new(28, 24, 44), Rgb::new(18, 16, 32), Rgb::new(10, 10, 22)],
            star_color: Rgb::new(212, 232, 255),
            star_vis: 0.4,
        },
    ),
    (
        hr(20.5),
        PresetTodFrame {
            sky: [Rgb::new(8, 10, 20), Rgb::new(15, 19, 36), Rgb::new(24, 27, 50), Rgb::new(36, 35, 66), Rgb::new(54, 40, 78), Rgb::new(76, 46, 90)],
            clouds: [Rgb::new(18, 24, 46), Rgb::new(30, 40, 68), Rgb::new(46, 54, 90), Rgb::new(80, 56, 108), Rgb::new(118, 64, 122), Rgb::new(28, 34, 60)],
            aurora: [Rgb::new(16, 26, 48), Rgb::new(22, 66, 94), Rgb::new(38, 126, 154), Rgb::new(78, 186, 202), Rgb::new(186, 88, 168), Rgb::new(118, 60, 136)],
            water: [Rgb::new(8, 12, 22), Rgb::new(14, 22, 40), Rgb::new(24, 52, 78), Rgb::new(44, 114, 138), Rgb::new(118, 52, 108), Rgb::new(160, 62, 118)],
            sun: [Rgb::new(92, 62, 124), Rgb::new(220, 100, 158), Rgb::new(126, 214, 232), Rgb::new(238, 186, 228)],
            ridge: [Rgb::new(32, 28, 52), Rgb::new(22, 20, 38), Rgb::new(14, 14, 28), Rgb::new(8, 9, 18)],
            star_color: Rgb::new(190, 232, 255),
            star_vis: 0.9,
        },
    ),
    (
        hr(22.5),
        PresetTodFrame {
            sky: [Rgb::new(6, 8, 17), Rgb::new(12, 16, 32), Rgb::new(20, 24, 46), Rgb::new(30, 30, 60), Rgb::new(46, 34, 72), Rgb::new(66, 40, 84)],
            clouds: [Rgb::new(17, 23, 42), Rgb::new(27, 37, 64), Rgb::new(43, 50, 86), Rgb::new(77, 54, 106), Rgb::new(114, 62, 120), Rgb::new(27, 33, 58)],
            aurora: [Rgb::new(15, 25, 46), Rgb::new(21, 66, 94), Rgb::new(37, 128, 156), Rgb::new(78, 188, 204), Rgb::new(186, 88, 168), Rgb::new(117, 59, 135)],
            water: [Rgb::new(7, 11, 21), Rgb::new(13, 21, 39), Rgb::new(23, 51, 77), Rgb::new(43, 113, 138), Rgb::new(118, 51, 108), Rgb::new(159, 61, 118)],
            sun: [Rgb::new(92, 60, 124), Rgb::new(219, 99, 157), Rgb::new(124, 214, 232), Rgb::new(237, 185, 228)],
            ridge: [Rgb::new(30, 26, 48), Rgb::new(20, 18, 36), Rgb::new(13, 13, 26), Rgb::new(7, 8, 17)],
            star_color: Rgb::new(190, 232, 255),
            star_vis: 1.0,
        },
    ),
];

/// Luminance-aware atmospheric grading used for single-snapshot CanvasCycle JSON scenes
/// and static custom images that don't carry embedded Living Worlds multi-palette timelines.
#[derive(Clone, Copy)]
struct AtmosphericGrade {
    gain: (f32, f32, f32),
    shadow_tint: (f32, f32, f32),
    shadow_strength: f32,
    saturation: f32,
    emissive_protect: f32,
}

impl AtmosphericGrade {
    fn lerp(self, other: Self, t: f32) -> Self {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Self {
            gain: (
                l(self.gain.0, other.gain.0),
                l(self.gain.1, other.gain.1),
                l(self.gain.2, other.gain.2),
            ),
            shadow_tint: (
                l(self.shadow_tint.0, other.shadow_tint.0),
                l(self.shadow_tint.1, other.shadow_tint.1),
                l(self.shadow_tint.2, other.shadow_tint.2),
            ),
            shadow_strength: l(self.shadow_strength, other.shadow_strength),
            saturation: l(self.saturation, other.saturation),
            emissive_protect: l(self.emissive_protect, other.emissive_protect),
        }
    }

    fn apply(self, c: Rgb, avg_lum: f32) -> Rgb {
        // Moderate darkening automatically for scenes that are already nocturnal/dark
        // (e.g. Haunted Ruins, Crystal Caves) so they never crush to flat black.
        let scene_dark_factor = ((avg_lum - 0.14) / 0.28).clamp(0.28, 1.0);
        let eff_gain = (
            1.0 + (self.gain.0 - 1.0) * scene_dark_factor,
            1.0 + (self.gain.1 - 1.0) * scene_dark_factor,
            1.0 + (self.gain.2 - 1.0) * scene_dark_factor,
        );
        let eff_shadow = self.shadow_strength * scene_dark_factor;
        let eff_sat = 1.0 + (self.saturation - 1.0) * scene_dark_factor;

        let lum = (0.299 * c.0 + 0.587 * c.1 + 0.114 * c.2) / 255.0;
        // Protect bright emissive accents (lanterns, campfires, stars, moonlit foam)
        let em_raw = ((lum - 0.66) / 0.30).clamp(0.0, 1.0);
        let em = em_raw * em_raw * (3.0 - 2.0 * em_raw) * self.emissive_protect;

        // Slight scotopic desaturation at night
        let luma_v = lum * 255.0;
        let sr = luma_v + (c.0 - luma_v) * eff_sat;
        let sg = luma_v + (c.1 - luma_v) * eff_sat;
        let sb = luma_v + (c.2 - luma_v) * eff_sat;

        // Directional tint gain + ambient shadow fill
        let shadow_mask = (1.0 - lum).powf(1.35) * eff_shadow;
        let gr = sr * eff_gain.0 * (1.0 - shadow_mask) + self.shadow_tint.0 * shadow_mask;
        let gg = sg * eff_gain.1 * (1.0 - shadow_mask) + self.shadow_tint.1 * shadow_mask;
        let gb = sb * eff_gain.2 * (1.0 - shadow_mask) + self.shadow_tint.2 * shadow_mask;

        // Blend back toward crisp original hue for glowing highlights
        Rgb(
            (gr + (c.0 - gr) * em).clamp(0.0, 255.0),
            (gg + (c.1 - gg) * em).clamp(0.0, 255.0),
            (gb + (c.2 - gb) * em).clamp(0.0, 255.0),
        )
    }
}

const ATMOSPHERIC_TOD: [(f32, AtmosphericGrade); 8] = [
    (
        hr(0.0), // Midnight
        AtmosphericGrade {
            gain: (0.36, 0.44, 0.72),
            shadow_tint: (12.0, 20.0, 56.0),
            shadow_strength: 0.42,
            saturation: 0.74,
            emissive_protect: 0.62,
        },
    ),
    (
        hr(4.75), // Pre-Dawn
        AtmosphericGrade {
            gain: (0.50, 0.54, 0.80),
            shadow_tint: (24.0, 24.0, 66.0),
            shadow_strength: 0.34,
            saturation: 0.82,
            emissive_protect: 0.48,
        },
    ),
    (
        hr(6.5), // Dawn
        AtmosphericGrade {
            gain: (1.04, 0.90, 0.92),
            shadow_tint: (72.0, 54.0, 96.0),
            shadow_strength: 0.18,
            saturation: 1.04,
            emissive_protect: 0.18,
        },
    ),
    (
        hr(9.5), // Morning (neutral faithful daylight)
        AtmosphericGrade {
            gain: (1.02, 1.01, 1.00),
            shadow_tint: (160.0, 180.0, 210.0),
            shadow_strength: 0.03,
            saturation: 1.02,
            emissive_protect: 0.0,
        },
    ),
    (
        hr(13.0), // Noon (identity)
        AtmosphericGrade {
            gain: (1.0, 1.0, 1.0),
            shadow_tint: (200.0, 220.0, 240.0),
            shadow_strength: 0.0,
            saturation: 1.0,
            emissive_protect: 0.0,
        },
    ),
    (
        hr(16.0), // Late Afternoon
        AtmosphericGrade {
            gain: (1.06, 0.98, 0.88),
            shadow_tint: (110.0, 82.0, 74.0),
            shadow_strength: 0.08,
            saturation: 1.04,
            emissive_protect: 0.0,
        },
    ),
    (
        hr(18.25), // Sunset / Golden Hour
        AtmosphericGrade {
            gain: (1.12, 0.84, 0.68),
            shadow_tint: (68.0, 34.0, 78.0),
            shadow_strength: 0.24,
            saturation: 1.08,
            emissive_protect: 0.24,
        },
    ),
    (
        hr(20.5), // Dusk -> Night
        AtmosphericGrade {
            gain: (0.48, 0.50, 0.78),
            shadow_tint: (18.0, 20.0, 62.0),
            shadow_strength: 0.36,
            saturation: 0.80,
            emissive_protect: 0.52,
        },
    ),
];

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
    custom_tod: [Rgb; 240],
    custom_avg_lum: f32,
    custom_cycles: Vec<CycleRange>,
    custom_timeline: Vec<TimelineKeyframe>,
    time: f32,
    tod_enabled: bool,
    tod_secs: f32,
    last_tod_key: i64,
}

impl PaletteEngine {
    pub fn new(
        preset: ScenePreset,
        custom_data: Option<CustomPaletteData>,
        time_of_day: bool,
        tod_secs: f32,
    ) -> Self {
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
            custom_tod: [Rgb::new(0, 0, 0); 240],
            custom_avg_lum: 0.35,
            custom_cycles: Vec::new(),
            custom_timeline: Vec::new(),
            time: 0.0,
            tod_enabled: time_of_day,
            tod_secs: tod_secs.rem_euclid(SECS_PER_DAY),
            last_tod_key: i64::MIN,
        };

        if preset == ScenePreset::CustomImage
            && let Some(data) = custom_data
        {
            let mut lum_sum = 0.0f32;
            for i in 0..240 {
                let c = Rgb::new(data.colors[i].r, data.colors[i].g, data.colors[i].b);
                engine.base_custom[i] = c;
                engine.custom_tod[i] = c;
                lum_sum += (0.299 * c.0 + 0.587 * c.1 + 0.114 * c.2) / 255.0;
            }
            engine.custom_avg_lum = lum_sum / 240.0;
            engine.custom_cycles = data.cycles;
            engine.custom_timeline = data.timeline;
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
        engine.update_time_of_day(time_of_day, tod_secs);
        engine.apply_phase(true);
        engine
    }

    pub fn update_time_of_day(&mut self, enabled: bool, secs: f32) {
        let clamped = secs.rem_euclid(SECS_PER_DAY);
        let key = if enabled { 1 } else { -1 };
        if key == self.last_tod_key
            && (!enabled || (clamped - self.tod_secs).abs() < 0.01)
        {
            return;
        }
        self.tod_enabled = enabled;
        self.tod_secs = clamped;
        self.last_tod_key = key;

        if self.preset == ScenePreset::CustomImage {
            if !enabled {
                self.custom_tod.copy_from_slice(&self.base_custom);
            } else if !self.custom_timeline.is_empty() {
                // Authentic Living Worlds multi-palette timeline with smooth sub-second blending.
                let stops: Vec<(f32, usize)> = self
                    .custom_timeline
                    .iter()
                    .enumerate()
                    .map(|(idx, kf)| (kf.offset_secs, idx))
                    .collect();
                let (bi, ai, t) = timeline_bracket(&stops, clamped, true);
                let before = &self.custom_timeline[stops[bi].1].colors;
                let after = &self.custom_timeline[stops[ai].1].colors;
                for i in 0..240 {
                    let ca = Rgb::new(before[i].r, before[i].g, before[i].b);
                    let cb = Rgb::new(after[i].r, after[i].g, after[i].b);
                    self.custom_tod[i] = ca.lerp_smooth(cb, t);
                }
            } else {
                let (bi, ai, t) = timeline_bracket(&ATMOSPHERIC_TOD, clamped, true);
                let grade = ATMOSPHERIC_TOD[bi].1.lerp(ATMOSPHERIC_TOD[ai].1, t);
                for i in 0..240 {
                    self.custom_tod[i] = grade.apply(self.base_custom[i], self.custom_avg_lum);
                }
            }
            return;
        }

        if !enabled {
            self.load_preset_ramps(self.preset);
            return;
        }

        let timeline = preset_tod_timeline(self.preset);
        let (bi, ai, t) = timeline_bracket(timeline, clamped, true);
        let frame = timeline[bi].1.lerp(timeline[ai].1, t);
        for i in 0..32 {
            self.base_sky[i] = sample_stops(&frame.sky, i as f32 / 31.0);
            self.base_clouds[i] = sample_loop(&frame.clouds, i as f32 / 32.0);
            self.base_aurora[i] = sample_loop(&frame.aurora, i as f32 / 32.0);
            let phase = (i as f32 / 32.0) * std::f32::consts::TAU;
            let glow = (0.5 + 0.5 * phase.sin()).powf(4.0) * frame.star_vis.clamp(0.0, 1.0);
            self.base_stars[i] = self.base_sky[0].lerp(frame.star_color, glow);
            self.base_sun[i] = sample_loop(&frame.sun, i as f32 / 32.0);
        }
        for i in 0..64 {
            self.base_water[i] = sample_loop(&frame.water, i as f32 / 64.0);
        }
        for i in 0..16 {
            self.base_ridge[i] = sample_stops(&frame.ridge, i as f32 / 15.0);
        }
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

    pub fn tick(
        &mut self,
        dt_secs: f32,
        speed: f32,
        blend_shift: bool,
        time_of_day: bool,
        tod_secs: f32,
    ) {
        let step = (dt_secs * speed).clamp(0.0, 2.0);
        self.time += step;
        if self.time > 100_000.0 {
            self.time = self.time.rem_euclid(10_000.0);
        }
        self.update_time_of_day(time_of_day, tod_secs);
        self.apply_phase(blend_shift);
    }

    pub fn refresh_tod_now(&mut self, blend_shift: bool, time_of_day: bool, tod_secs: f32) {
        self.update_time_of_day(time_of_day, tod_secs);
        self.apply_phase(blend_shift);
    }

    fn apply_phase(&mut self, blend_shift: bool) {
        let t = self.time;

        if self.preset == ScenePreset::CustomImage {
            if self.custom_cycles.is_empty() {
                // Static raster image: subtle atmospheric brightness shimmer.
                let breath = 0.96 + 0.04 * (t * 0.45).sin();
                for i in 0..240 {
                    self.colors[i] = self.custom_tod[i].scale(breath).to_quad();
                }
            } else {
                // Ported directly from jhuckaby/canvascycle palette.js (BlendShift + reverse 0..=5).
                let mut work = [Rgb::new(0, 0, 0); 240];
                work.copy_from_slice(&self.custom_tod);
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

pub struct TimelineKeyframe {
    pub offset_secs: f32,
    pub colors: [RgbQuadRaw; 240],
}

pub struct CustomPaletteData {
    pub colors: [RgbQuadRaw; 240],
    pub cycles: Vec<CycleRange>,
    pub timeline: Vec<TimelineKeyframe>,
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
                            timeline: Vec::new(),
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
    let base_v = v.get("base").unwrap_or(&v);

    let src_w = base_v
        .get("width")
        .and_then(|x| x.as_u64())
        .ok_or("Missing width in JSON")? as usize;
    let src_h = base_v
        .get("height")
        .and_then(|x| x.as_u64())
        .ok_or("Missing height in JSON")? as usize;
    if src_w == 0 || src_h == 0 {
        return Err("Invalid zero dimensions in JSON".into());
    }

    let colors_arr = base_v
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

    let pixels_arr = base_v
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
    if let Some(cyc_arr) = base_v.get("cycles").and_then(|x| x.as_array()) {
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

    // Optional Living Worlds multi-palette timeline: `palettes` + `timeline`.
    let mut timeline = Vec::new();
    if let (Some(pal_map), Some(tl_map)) = (
        v.get("palettes").and_then(|x| x.as_object()),
        v.get("timeline").and_then(|x| x.as_object()),
    ) {
        for (offset_str, pal_key_v) in tl_map {
            let Ok(offset_raw) = offset_str.trim().parse::<f32>() else {
                continue;
            };
            let Some(pal_key) = pal_key_v.as_str() else {
                continue;
            };
            let Some(pal_colors_arr) = pal_map
                .get(pal_key)
                .and_then(|p| p.get("colors"))
                .and_then(|c| c.as_array())
            else {
                continue;
            };
            let mut kf_colors = [RgbQuadRaw { r: 0, g: 0, b: 0 }; 240];
            for (i, entry) in pal_colors_arr.iter().take(240).enumerate() {
                if let Some(rgb) = entry.as_array()
                    && rgb.len() >= 3
                {
                    kf_colors[i] = RgbQuadRaw {
                        r: rgb[0].as_u64().unwrap_or(0).min(255) as u8,
                        g: rgb[1].as_u64().unwrap_or(0).min(255) as u8,
                        b: rgb[2].as_u64().unwrap_or(0).min(255) as u8,
                    };
                }
            }
            timeline.push(TimelineKeyframe {
                offset_secs: offset_raw.rem_euclid(SECS_PER_DAY),
                colors: kf_colors,
            });
        }
        timeline.sort_by(|a, b| a.offset_secs.total_cmp(&b.offset_secs));
        timeline.dedup_by(|a, b| (a.offset_secs - b.offset_secs).abs() < 0.5);
    }

    Ok((
        out,
        CustomPaletteData {
            colors,
            cycles,
            timeline,
        },
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_bracket_wraps_midnight() {
        let stops = [(hr(2.0), 0), (hr(10.0), 1), (hr(22.0), 2)];
        // 00:00 sits halfway between 22:00 (-2h) and 02:00 (+2h)
        let (bi, ai, t) = timeline_bracket(&stops, 0.0, false);
        assert_eq!((bi, ai), (2, 0));
        assert!((t - 0.5).abs() < 1e-4);

        // Exact keyframe match at 10:00
        let (bi2, _, t2) = timeline_bracket(&stops, hr(10.0), false);
        assert_eq!(bi2, 1);
        assert!(t2.abs() < 1e-4);

        // 23:00 is 1/4 of the way from 22:00 to 02:00
        let (bi3, ai3, t3) = timeline_bracket(&stops, hr(23.0), false);
        assert_eq!((bi3, ai3), (2, 0));
        assert!((t3 - 0.25).abs() < 1e-4);
    }

    #[test]
    fn procedural_palette_shifts_brightness_with_time_of_day() {
        let night = PaletteEngine::new(ScenePreset::DuskLake, None, true, hr(0.0));
        let noon = PaletteEngine::new(ScenePreset::DuskLake, None, true, hr(13.0));
        let night_lum = night.colors[0].r as f32 + night.colors[0].g as f32 + night.colors[0].b as f32;
        let noon_lum = noon.colors[0].r as f32 + noon.colors[0].g as f32 + noon.colors[0].b as f32;
        assert!(noon_lum > night_lum * 3.0, "noon sky ({noon_lum}) should be much brighter than midnight ({night_lum})");

        let off_night = PaletteEngine::new(ScenePreset::DuskLake, None, false, hr(0.0));
        let off_noon = PaletteEngine::new(ScenePreset::DuskLake, None, false, hr(13.0));
        assert_eq!(off_night.colors[0], off_noon.colors[0]);
    }

    #[test]
    fn atmospheric_grade_keeps_noon_faithful_and_cools_midnight() {
        let mut colors = [RgbQuadRaw { r: 120, g: 130, b: 120 }; 240];
        colors[10] = RgbQuadRaw { r: 255, g: 180, b: 60 }; // bright emissive accent
        let make_data = |c| CustomPaletteData {
            colors: c,
            cycles: Vec::new(),
            timeline: Vec::new(),
        };
        let base_off = PaletteEngine::new(ScenePreset::CustomImage, Some(make_data(colors)), false, hr(13.0));
        let noon = PaletteEngine::new(ScenePreset::CustomImage, Some(make_data(colors)), true, hr(13.0));
        let midnight = PaletteEngine::new(ScenePreset::CustomImage, Some(make_data(colors)), true, hr(0.0));

        assert!((noon.colors[0].r as i32 - base_off.colors[0].r as i32).abs() <= 2);
        assert!(midnight.colors[0].b > midnight.colors[0].r, "midnight midtone should shift cooler blue");
        assert!(midnight.colors[10].r > midnight.colors[0].r * 2, "emissive highlight should stay bright at night");
    }

    #[test]
    fn embedded_living_worlds_timeline_interpolates_palettes() {
        let mut base = [RgbQuadRaw { r: 100, g: 100, b: 100 }; 240];
        let mut night = [RgbQuadRaw { r: 10, g: 20, b: 60 }; 240];
        let mut day = [RgbQuadRaw { r: 210, g: 220, b: 240 }; 240];
        base[0] = RgbQuadRaw { r: 50, g: 50, b: 50 };
        night[0] = RgbQuadRaw { r: 10, g: 20, b: 60 };
        day[0] = RgbQuadRaw { r: 210, g: 220, b: 240 };
        let data = CustomPaletteData {
            colors: base,
            cycles: Vec::new(),
            timeline: vec![
                TimelineKeyframe { offset_secs: 0.0, colors: night },
                TimelineKeyframe { offset_secs: hr(12.0), colors: day },
            ],
        };
        let eng = PaletteEngine::new(ScenePreset::CustomImage, Some(data), true, hr(6.0));
        // At 06:00, halfway between 00:00 night and 12:00 day using gamma-2.0 perceptual lerp_smooth
        // (then scaled by static breath 0.96 at t=0): sqrt((10^2+210^2)/2)*0.96 ≈ 143, etc.
        assert!((eng.colors[0].r as i32 - 143).abs() <= 6);
        assert!((eng.colors[0].g as i32 - 150).abs() <= 6);
        assert!((eng.colors[0].b as i32 - 168).abs() <= 6);
    }
}
