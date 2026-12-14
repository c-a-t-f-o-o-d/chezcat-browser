//! Static, first-party theme artwork shared by the trusted start page and picker.
//! SVG contains only bounded shapes and gradients: no script, external resource,
//! animation, filters, or executable theme content. Native previews use the same
//! source and the browser's own SVG rasterizer.

use crate::paint::Canvas;
use crate::themes::{BackgroundKind, CompanionKind, LightStyle, SeasonalDecoration, Theme};
use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::{Arc, Mutex, OnceLock};

const WIDTH: usize = 1600;
const HEIGHT: usize = 1000;
const PREVIEW_ENTRIES: usize = 24;

fn blend(a: u32, b: u32, amount: u32) -> u32 {
    let amount = amount.min(100);
    let channel = |shift: u32| ((((a >> shift) & 255u32) * (100 - amount)
        + ((b >> shift) & 255u32) * amount + 50) / 100) << shift;
    channel(16) | channel(8) | channel(0)
}

fn number(seed: u32, index: u32, limit: u32) -> u32 {
    seed.wrapping_mul(1_664_525).wrapping_add(index.wrapping_mul(1_013_904_223))
        .rotate_left(index % 29) % limit.max(1)
}

struct Art { source: String }

impl Art {
    fn new(theme: &Theme, width: usize, height: usize) -> Self {
        let p = theme.palette;
        let mut source = String::with_capacity(18_000);
        if theme.id == crate::themes::DEFAULT_ID {
            let _ = write!(source, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {WIDTH} {HEIGHT}\"><rect width=\"1600\" height=\"1000\" fill=\"#{:06x}\"/>", p.background);
            return Self { source };
        }
        let _ = write!(source, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {WIDTH} {HEIGHT}\"><defs><linearGradient id=\"sky\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1000\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#{:06x}\"/><stop offset=\"1\" stop-color=\"#{:06x}\"/></linearGradient><radialGradient id=\"ambient\"><stop offset=\"0\" stop-color=\"#{:06x}\" stop-opacity=\"0.2\"/><stop offset=\"1\" stop-color=\"#{:06x}\" stop-opacity=\"0\"/></radialGradient>",
            p.background, blend(p.background, p.accent, 5), p.accent, p.accent);
        for (index, color) in theme.decoration.lights.colors().iter().enumerate() {
            let _ = write!(source, "<radialGradient id=\"bulb{index}\"><stop offset=\"0\" stop-color=\"#{color:06x}\" stop-opacity=\"0.44\"/><stop offset=\"0.4\" stop-color=\"#{color:06x}\" stop-opacity=\"0.15\"/><stop offset=\"1\" stop-color=\"#{color:06x}\" stop-opacity=\"0\"/></radialGradient>");
        }
        source.push_str("</defs><rect width=\"1600\" height=\"1000\" fill=\"url(#sky)\"/>");
        Self { source }
    }

    fn path(&mut self, data: &str, fill: u32, alpha: f32) {
        let _ = write!(self.source, "<path d=\"{data}\" fill=\"#{fill:06x}\" fill-opacity=\"{alpha:.3}\"/>");
    }

    fn stroke(&mut self, data: &str, color: u32, width: f32, alpha: f32) {
        let _ = write!(self.source, "<path d=\"{data}\" fill=\"none\" stroke=\"#{color:06x}\" stroke-width=\"{width:.2}\" stroke-opacity=\"{alpha:.3}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>");
    }

    fn ellipse(&mut self, x: f32, y: f32, rx: f32, ry: f32, color: u32, alpha: f32) {
        let _ = write!(self.source, "<ellipse cx=\"{x:.2}\" cy=\"{y:.2}\" rx=\"{rx:.2}\" ry=\"{ry:.2}\" fill=\"#{color:06x}\" fill-opacity=\"{alpha:.3}\"/>");
    }

    fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, radius: i32, color: u32, alpha: f32) {
        let _ = write!(self.source, "<rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" rx=\"{radius}\" fill=\"#{color:06x}\" fill-opacity=\"{alpha:.3}\"/>");
    }

    fn ambient(&mut self, x: i32, y: i32, rx: i32, ry: i32) {
        let _ = write!(self.source, "<ellipse cx=\"{x}\" cy=\"{y}\" rx=\"{rx}\" ry=\"{ry}\" fill=\"url(#ambient)\"/>");
    }

    fn rim(&mut self, data: &str, theme: &Theme, strong: bool) {
        let color = blend(theme.palette.accent, theme.page_text, 35);
        for (width, alpha) in if strong {
            [(42.0, 0.018), (26.0, 0.035), (14.0, 0.07), (5.0, 0.18), (1.6, 0.8)]
        } else {
            [(24.0, 0.009), (16.0, 0.018), (9.0, 0.035), (3.0, 0.1), (1.3, 0.5)]
        } {
            self.stroke(data, color, width, alpha);
        }
    }

    fn orbit(&mut self, theme: &Theme) {
        let body = blend(theme.palette.background, 0x000000, if theme.dark { 15 } else { 3 });
        match theme.id {
            38 | 42 | 49 => {
                self.path("M-100 1000 Q800 690 1700 1000 Z", body, 0.85);
                self.rim("M-100 1000 Q800 690 1700 1000", theme, theme.id == 42);
            }
            39 | 43 => {
                self.path("M1600 100 Q1550 800 1000 1000 L1600 1000 Z", body, 0.9);
                self.rim("M1600 100 Q1550 800 1000 1000", theme, theme.id == 43);
            }
            45 | 50 => {
                self.path("M0 180 Q80 790 580 1000 L0 1000 Z", body, 0.9);
                self.rim("M0 180 Q80 790 580 1000", theme, false);
            }
            _ => {
                self.path("M-150 1000 Q800 -620 1750 1000 Z", body, 0.82);
                self.rim("M-150 1000 Q800 -620 1750 1000", theme,
                    matches!(theme.id, 40 | 44 | 46 | 52));
            }
        }
    }

    fn stars(&mut self, theme: &Theme, count: u32) {
        for index in 0..count {
            let x = number(u32::from(theme.id), index * 2, 1560) as f32 + 20.0;
            let y = number(u32::from(theme.id) + 19, index * 2 + 1, 960) as f32 + 20.0;
            if x > 300.0 && x < 1300.0 && y > 150.0 && y < 790.0 { continue; }
            let radius = 0.7 + (index % 3) as f32 * 0.35;
            self.ellipse(x, y, radius, radius, theme.page_text, 0.3 + (index % 4) as f32 * 0.1);
        }
    }

    fn moon(&mut self, theme: &Theme) {
        let moon = blend(theme.page_text, theme.palette.accent, 30);
        self.ambient(1400, 810, 230, 190);
        self.ellipse(1400.0, 825.0, 72.0, 72.0, moon, 0.68);
        self.ellipse(1374.0, 806.0, 69.0, 69.0, theme.palette.background, 1.0);
        for (x, y, radius) in [(1433.0, 803.0, 7.0), (1429.0, 846.0, 11.0), (1408.0, 876.0, 5.0)] {
            self.ellipse(x, y, radius, radius, theme.palette.background, 0.22);
        }
    }

    fn waves(&mut self, theme: &Theme) {
        self.ambient(180, 250, 700, 400);
        self.ambient(1420, 900, 650, 280);
        let color = theme.palette.accent;
        for (index, offset) in [0, 35, 70].into_iter().enumerate() {
            let data = format!("M-60 {} C350 {},470 {},870 {} S1360 {},1670 {}",
                1010 - offset, 660 - offset, 1110 - offset, 900 - offset,
                650 - offset, 810 - offset);
            self.stroke(&data, color, 1.3 + index as f32, 0.12 + index as f32 * 0.035);
        }
    }

    fn material(&mut self, theme: &Theme) {
        self.ambient(1400, 40, 900, 680);
        if theme.id == 19 {
            self.stroke("M0 820 L80 787 103 814 170 766 202 780 247 738 M103 814 L121 869 187 892 M1600 700 L1520 743 1473 719 1410 777 1385 762", theme.palette.accent, 1.2, 0.23);
        } else if theme.id == 21 {
            for index in 0..12 {
                let y = 780 + index * 19;
                self.stroke(&format!("M-30 {y} Q480 {} 850 {y} T1650 {}", y - 30, y + 8),
                    theme.palette.accent, 1.0, 0.08);
            }
        } else {
            for index in 0..72 {
                let x = number(u32::from(theme.id) + 7, index, 1600);
                let y = number(u32::from(theme.id) + 33, index + 1, 1000);
                self.stroke(&format!("M{x} {y} l{} {}", 12 + index % 55, 4 + index % 13),
                    theme.page_text, 0.6, 0.025);
            }
        }
    }

    fn landscape(&mut self, theme: &Theme) {
        let p = theme.palette;
        let far = blend(p.background, p.accent, if theme.dark { 19 } else { 13 });
        let near = blend(p.background, p.accent, if theme.dark { 34 } else { 23 });
        match theme.id {
            26 | 54 | 57 | 58 => {
                self.rect(0, 825, 1600, 175, 0, far, 1.0);
                for index in 0..16 {
                    let y = 830 + index * 11;
                    self.stroke(&format!("M0 {y} Q400 {} 800 {y} T1600 {y}", y + 6), p.accent, 1.0, 0.08);
                }
                if theme.id == 57 {
                    self.stroke("M-40 950 Q400 730 810 910 T1640 840", near, 54.0, 0.65);
                    self.stroke("M-40 950 Q400 730 810 910 T1640 840", p.accent, 9.0, 0.2);
                }
            }
            27 | 53 | 59 => {
                for side in [0, 1] {
                    for index in 0..6 {
                        let x = if side == 0 { 18 + index * 28 } else { 1582 - index * 28 };
                        self.stroke(&format!("M{x} 1000 Q{} 690 {x} 310", x + if side == 0 { 24 } else { -24 }), near, 7.0, 0.7);
                        for leaf in 0..5 {
                            let y = 350 + leaf * 109 + index * 13;
                            self.ellipse(x as f32 + if side == 0 { 25.0 } else { -25.0 }, y as f32,
                                45.0, 15.0, near, 0.38);
                        }
                    }
                }
            }
            28 | 55 | 60 => {
                self.path("M0 915 Q300 690 650 870 T1600 810 L1600 1000 H0 Z", far, 1.0);
                self.path("M0 980 Q450 790 830 930 T1600 900 L1600 1000 H0 Z", near, 0.9);
                self.stroke("M0 915 Q300 690 650 870 T1600 810", p.accent, 1.2, 0.2);
            }
            30 => self.blossoms(theme),
            _ => {
                self.path("M0 930 L90 850 185 889 310 725 435 860 580 810 690 900 825 812 940 870 1090 740 1235 875 1390 800 1600 900 V1000 H0 Z", far, 1.0);
                self.path("M0 970 L180 885 330 945 490 880 680 965 830 890 980 944 1160 862 1370 958 1510 880 1600 940 V1000 H0 Z", near, 1.0);
                self.path("M275 772 L310 725 353 779 325 766 312 752 300 774 Z M1052 784 L1090 740 1134 784 1100 770 1088 758 1075 782 Z", theme.page_text, 0.23);
            }
        }
        if matches!(theme.id, 25 | 56) { self.stars(theme, 18); }
    }

    fn geometric(&mut self, theme: &Theme) {
        let p = theme.palette;
        match theme.id {
            71 | 76 => {
                for index in 0..12 {
                    let x = 24 + index * 16;
                    self.stroke(&format!("M{x} 80 V920 M{} 80 V920", 1600 - x), p.accent, 0.6, 0.09);
                }
                for index in 0..8 {
                    let y = 32 + index * 17;
                    self.stroke(&format!("M0 {y} H1600 M0 {} H1600", 1000 - y), p.accent, 0.6, 0.07);
                }
            }
            74 => {
                self.path("M0 700 L280 1000 H210 L0 790 Z", p.accent, 0.7);
                self.path("M0 800 L200 1000 H174 L0 826 Z", theme.page_text, 0.45);
            }
            31 | 34 | 75 => {
                self.ellipse(1510.0, 500.0, 250.0, 350.0, p.accent, 0.12);
                self.rect(32, 260, 6, 370, 3, p.accent, 0.3);
            }
            _ => {
                self.ellipse(-20.0, 60.0, 250.0, 250.0, p.accent, 0.14);
                self.ellipse(1600.0, 1020.0, 260.0, 260.0, p.accent, 0.2);
                self.stroke("M1410 0 Q1420 150 1600 160", p.accent, 4.0, 0.18);
            }
        }
    }

    fn lights(&mut self, theme: &Theme) {
        let colors = theme.decoration.lights.colors();
        if colors.is_empty() { return; }
        let wire = if theme.dark { 0x151d19 } else { 0x405348 };
        self.stroke("M46 962 V58 Q228 115 410 57 Q605 115 800 57 Q995 115 1190 57 Q1372 115 1554 58 V962", wire, 3.8, 0.92);
        self.stroke("M46 962 V58 Q228 115 410 57 Q605 115 800 57 Q995 115 1190 57 Q1372 115 1554 58 V962", blend(wire, theme.page_text, 25), 1.0, 0.45);
        for index in 0..25 {
            let x = 82.0 + index as f32 * 60.0;
            let (start, end, from, to) = if x < 410.0 { (46.0, 410.0, 58.0, 57.0) }
                else if x < 800.0 { (410.0, 800.0, 57.0, 57.0) }
                else if x < 1190.0 { (800.0, 1190.0, 57.0, 57.0) }
                else { (1190.0, 1554.0, 57.0, 58.0) };
            let t = (x - start) / (end - start);
            let y = (1.0 - t) * (1.0 - t) * from + 2.0 * (1.0 - t) * t * 115.0 + t * t * to;
            self.bulb(x, y, index as usize % colors.len(), colors[index as usize % colors.len()], wire);
        }
        for side in [0, 1] {
            for index in 0..11 {
                let x = if side == 0 { 46.0 } else { 1554.0 };
                let y = 155.0 + index as f32 * 73.0;
                let color_index = (index + side * 2) as usize % colors.len();
                self.bulb(x, y, color_index, colors[color_index], wire);
            }
        }
    }

    fn bulb(&mut self, x: f32, y: f32, index: usize, color: u32, wire: u32) {
        let _ = write!(self.source, "<ellipse cx=\"{x:.1}\" cy=\"{:.1}\" rx=\"25\" ry=\"30\" fill=\"url(#bulb{index})\"/>", y + 8.0);
        self.stroke(&format!("M{x:.1} {y:.1} v8"), wire, 3.0, 1.0);
        self.rect((x - 4.0) as i32, (y + 5.0) as i32, 8, 6, 1, 0x34423a, 1.0);
        self.ellipse(x, y + 17.0, 6.5, 11.0, blend(color, 0xffffff, 20), 0.96);
        self.ellipse(x - 1.7, y + 14.0, 1.9, 5.0, 0xffffff, 0.72);
        self.ellipse(x, y + 22.0, 2.0, 3.0, color, 0.8);
    }

    fn pine(&mut self, theme: &Theme) {
        let green = if theme.dark { 0x355945 } else { 0x52765a };
        for side in [0, 1] {
            let _ = write!(self.source, "<g transform=\"translate({} 0) scale({} 1)\">", if side == 0 { 0 } else { 1600 }, if side == 0 { 1 } else { -1 });
            self.stroke("M30 990 Q150 900 290 940", green, 3.0, 0.8);
            for index in 0..10 {
                let x = 48 + index * 23;
                let y = 976 - index * 5;
                self.stroke(&format!("M{x} {y} l-12 -26 M{x} {y} l19 13"), green, 2.0, 0.7);
            }
            self.source.push_str("</g>");
        }
    }

    fn blossoms(&mut self, theme: &Theme) {
        let flower = blend(theme.palette.accent, theme.page_text, 50);
        for side in [0, 1] {
            let x = if side == 0 { 80.0 } else { 1520.0 };
            self.stroke(&format!("M{x} 1000 Q{} 875 {x} 760", x + if side == 0 { 70.0 } else { -70.0 }), blend(theme.palette.accent, theme.palette.background, 40), 2.3, 0.7);
            for index in 0..6 {
                let cx = x + if side == 0 { 18.0 } else { -18.0 } * (index % 3) as f32;
                let cy = 805.0 + index as f32 * 29.0;
                for petal in 0..5 {
                    let angle = petal as f32 * std::f32::consts::TAU / 5.0;
                    self.ellipse(cx + angle.cos() * 8.0, cy + angle.sin() * 8.0, 6.0, 5.0, flower, 0.7);
                }
                self.ellipse(cx, cy, 2.7, 2.7, theme.palette.accent, 0.8);
            }
        }
    }

    fn seasonal(&mut self, theme: &Theme) {
        let p = theme.palette;
        match theme.decoration.seasonal {
            SeasonalDecoration::None => {}
            SeasonalDecoration::Pine => self.pine(theme),
            SeasonalDecoration::Snow => {
                self.path("M0 970 Q450 900 820 970 T1600 950 V1000 H0 Z", theme.page_text, 0.1);
                self.stars(theme, 95);
            }
            SeasonalDecoration::Ribbon => {
                self.stroke("M0 820 Q70 920 280 1000 M1320 0 Q1500 80 1600 230", p.accent, 20.0, 0.22);
                self.stroke("M0 820 Q70 920 280 1000 M1320 0 Q1500 80 1600 230", theme.page_text, 1.0, 0.18);
            }
            SeasonalDecoration::Candle => {
                self.pine(theme);
                self.ambient(1430, 875, 180, 160);
                self.rect(1408, 871, 42, 80, 5, 0xe5d7b4, 0.95);
                self.ellipse(1429.0, 856.0, 8.0, 17.0, 0xf4c16b, 0.82);
                self.ellipse(1429.0, 861.0, 3.0, 8.0, 0xfff0ce, 1.0);
                self.stroke("M1429 875 v-8", 0x675440, 1.4, 1.0);
            }
            SeasonalDecoration::Aurora => { self.waves(theme); self.stars(theme, 35); }
            SeasonalDecoration::AutumnLeaves => {
                for index in 0..12 {
                    let x = if index < 6 { 25 + index * 34 } else { 1580 - (index - 6) * 37 };
                    let y = 900 + number(17, index, 80);
                    let _ = write!(self.source, "<g transform=\"translate({x} {y}) rotate({})\">", index * 27);
                    self.path("M0 -23 L7 -12 20 -17 15 -3 25 4 9 11 8 24 0 17 -8 24 -9 11 -25 4 -15 -3 -20 -17 -7 -12 Z", blend(p.accent, 0xa65c30, (index % 3) * 17), 0.66);
                    self.stroke("M0 -18 V29", p.background, 1.1, 0.5);
                    self.source.push_str("</g>");
                }
            }
            SeasonalDecoration::Pumpkin => {
                self.ambient(1400, 925, 200, 95);
                for x in [1376.0, 1400.0, 1424.0] { self.ellipse(x, 925.0, 25.0, 34.0, 0xb86b32, 0.9); }
                self.stroke("M1400 893 q-3 -13 8 -17", 0x74613d, 6.0, 1.0);
                self.path("M1380 918 L1389 905 1394 920 Z M1406 920 L1412 905 1420 918 Z M1380 933 Q1400 953 1420 933 L1413 937 1407 933 1399 941 1392 934 Z", 0xffd28a, 0.92);
            }
            SeasonalDecoration::Blossom => self.blossoms(theme),
            SeasonalDecoration::Sunshine => {
                self.ellipse(1440.0, 910.0, 55.0, 55.0, p.accent, 0.18);
                self.ellipse(1440.0, 910.0, 35.0, 35.0, p.accent, 0.28);
            }
            SeasonalDecoration::Rain => {
                for index in 0..35 {
                    let x = if index % 2 == 0 { 20 + number(14, index, 190) } else { 1390 + number(12, index, 180) };
                    let y = number(24, index, 950) + 20;
                    self.stroke(&format!("M{x} {y} l-3 15"), theme.page_text, 1.0, 0.13);
                }
            }
            SeasonalDecoration::Fireflies => {
                self.path("M0 1000 L30 954 46 987 69 940 79 985 112 959 130 989 159 946 173 989 200 963 218 1000 Z M1350 1000 L1380 964 1392 991 1420 944 1430 988 1464 960 1486 990 1510 950 1530 987 1567 958 1588 1000 Z", p.accent, 0.18);
                for index in 0..16 {
                    let x = 30 + number(44, index, 1540);
                    let y = 850 + number(73, index, 100);
                    self.ellipse(x as f32, y as f32, 5.0, 5.0, 0xe4bd64, 0.08);
                    self.ellipse(x as f32, y as f32, 1.5, 1.5, 0xf8d983, 0.7);
                }
            }
            SeasonalDecoration::Lanterns => {
                for x in [105.0, 1495.0] {
                    self.stroke(&format!("M{x} 0 v90"), p.accent, 1.2, 0.5);
                    self.ellipse(x, 130.0, 34.0, 42.0, 0xab4148, 0.83);
                    self.ellipse(x, 130.0, 13.0, 41.0, 0xd66a60, 0.25);
                    self.rect((x - 20.0) as i32, 87, 40, 7, 2, p.accent, 0.75);
                    self.rect((x - 20.0) as i32, 166, 40, 7, 2, p.accent, 0.75);
                    self.stroke(&format!("M{x} 174 v27"), p.accent, 2.0, 0.7);
                }
            }
            SeasonalDecoration::Confetti => {
                for index in 0..45 {
                    let x = number(92, index, 1580);
                    let y = if index % 2 == 0 { number(33, index, 100) } else { 880 + number(61, index, 110) };
                    self.stroke(&format!("M{x} {y} l{} {}", 4 + index % 6, 4 + index % 8), p.accent, 2.0, 0.35);
                }
            }
        }
    }

    fn simple_cat(&mut self, theme: &Theme, x: i32, y: i32) {
        let fur = blend(theme.palette.background, theme.page_text, 30);
        let eyes = theme.palette.background;
        let _ = write!(self.source, "<g id=\"theme-companion\" transform=\"translate({x} {y})\">");
        // A compact sitting silhouette: two ears, two eyes and one curled tail.
        // No cable, raised paw, or overlapping outline that resembles a tail.
        let _ = write!(self.source, "<path id=\"cat-tail\" d=\"M48 110 C19 115 17 96 24 87\" fill=\"none\" stroke=\"#{fur:06x}\" stroke-width=\"8\" stroke-linecap=\"round\"/>");
        self.ellipse(74.0, 95.0, 30.0, 28.0, fur, 1.0);
        self.path("M48 65 L46 37 64 48 Q75 44 85 48 L103 37 100 67 Z", fur, 1.0);
        self.ellipse(74.0, 65.0, 27.0, 21.0, fur, 1.0);
        self.stroke("M61 65 h5 M83 65 h5", eyes, 2.5, 1.0);
        self.source.push_str("</g>");
    }

    fn cat(&mut self, theme: &Theme) {
        if theme.decoration.companion == CompanionKind::None { return; }
        let left = matches!(theme.id, 79 | 95 | 99);
        let sleeping = matches!(theme.id, 93 | 96 | 98);
        let (fur, light) = match theme.decoration.companion {
            CompanionKind::Tuxedo | CompanionKind::Black => (0x24272b, 0xe1dfd6),
            CompanionKind::Ginger => (0xaa7448, 0xe9ba85),
            CompanionKind::Silver => (0x818b94, 0xc8d0d5),
            CompanionKind::Calico => (0xb78a6b, 0xe5d8c5),
            _ => (0x8b7967, 0xc9b59b),
        };
        let outline = blend(theme.page_text, fur, 70);
        let translate = if left { 66 } else { 1290 };
        let _ = write!(self.source, "<g id=\"theme-companion\" transform=\"translate({translate} 780)\">");
        self.ellipse(112.0, 170.0, 100.0, 12.0, 0x000000, if theme.dark { 0.18 } else { 0.1 });
        if theme.decoration.lights != LightStyle::None {
            self.stroke(if left { "M-20 182 C50 207 130 176 225 175" } else { "M264 182 Q244 184 225 175" },
                0x3d5946, 2.2, 0.9);
        }
        // Exactly one tail, visibly separate from the front paw and light cord.
        self.stroke("M66 143 C20 158 5 119 32 104", outline, 17.0, 0.7);
        self.source.push_str("<path id=\"cat-tail\" d=\"M66 143 C20 158 5 119 32 104\" fill=\"none\"");
        let _ = write!(self.source, " stroke=\"#{fur:06x}\" stroke-width=\"15\" stroke-linecap=\"round\"/>");
        self.ellipse(100.0, 139.0, 58.0, 30.0, outline, 0.7);
        self.ellipse(100.0, 138.0, 56.0, 28.0, fur, 1.0);
        if sleeping {
            self.ellipse(140.0, 132.0, 26.0, 24.0, fur, 1.0);
            self.path("M120 117 L122 98 136 112 Z M148 111 L163 100 162 124 Z", fur, 1.0);
            self.stroke("M134 130 q4 4 8 0 M151 130 q4 4 7 0", light, 1.1, 0.7);
            self.ellipse(140.0, 153.0, 24.0, 6.0, light, 0.4);
        } else {
            self.ellipse(139.0, 113.0, 25.0, 42.0, fur, 1.0);
            self.ellipse(141.0, 75.0, 27.0, 25.0, outline, 0.9);
            self.ellipse(141.0, 75.0, 25.5, 23.5, fur, 1.0);
            self.path("M117 65 L119 34 137 53 Z M147 53 L167 36 165 69 Z", fur, 1.0);
            self.path("M122 56 L123 42 132 53 Z M152 54 L162 44 162 59 Z", light, 0.25);
            if theme.decoration.companion != CompanionKind::Black {
                self.path("M129 91 Q142 104 153 90 L150 125 137 133 128 114 Z", light, 0.84);
                self.ellipse(144.0, 87.0, 12.0, 7.0, light, 0.76);
            }
            self.ellipse(132.0, 74.0, 3.5, 2.3, 0xcfc79b, 0.95);
            self.ellipse(153.0, 74.0, 3.5, 2.3, 0xcfc79b, 0.95);
            self.ellipse(133.0, 74.0, 1.0, 2.2, 0x182124, 1.0);
            self.ellipse(154.0, 74.0, 1.0, 2.2, 0x182124, 1.0);
            self.path("M139 83 L146 83 143 87 Z", 0xbb9991, 0.9);
            self.stroke("M128 85 L108 81 M128 89 L107 91 M155 85 L175 81 M155 89 L175 93", light, 0.8, 0.55);
            self.stroke("M151 118 Q178 112 191 133", fur, 13.0, 1.0);
            self.ellipse(191.0, 133.0, 9.0, 6.0, light, 0.75);
            self.ellipse(127.0, 159.0, 14.0, 7.0, light, 0.68);
        }
        if matches!(theme.decoration.companion, CompanionKind::Tabby | CompanionKind::Ginger | CompanionKind::Silver) {
            for index in 0..4 { self.stroke(&format!("M{} 117 q-5 12 4 21", 65 + index * 15), 0x302c29, 3.0, 0.27); }
            self.stroke("M132 55 l4 8 5-7 5 7 6-8", 0x302c29, 2.0, 0.35);
        }
        if theme.decoration.lights != LightStyle::None {
            self.stroke("M225 175 C250 151 211 149 215 125 Q219 101 203 115", 0x3d5946, 2.2, 0.95);
            self.stroke("M225 175 Q177 190 164 174", 0x3d5946, 2.2, 0.9);
            self.ellipse(203.0, 115.0, 4.0, 7.0, theme.decoration.lights.colors()[0], 0.85);
        }
        self.source.push_str("</g>");
    }
}

/// Generate a single passive scene. The largest scene stays well below the
/// existing data-image and SVG shape budgets and has no timer-driven changes.
pub(crate) fn home_svg(theme: &Theme) -> String {
    if theme.id == crate::themes::DEFAULT_ID {
        // The plain default page needs only this small transparent companion,
        // not a viewport-sized raster on every input or hover repaint.
        let mut art = Art { source: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"144\" height=\"144\" viewBox=\"0 0 144 144\">".to_owned() };
        art.simple_cat(theme, 0, 0);
        art.source.push_str("</svg>");
        return art.source;
    }
    scene_svg(theme, WIDTH, HEIGHT)
}

fn scene_svg(theme: &Theme, width: usize, height: usize) -> String {
    let mut art = Art::new(theme, width, height);
    if theme.id == crate::themes::DEFAULT_ID {
        art.simple_cat(theme, 24, 832);
        art.source.push_str("</svg>");
        return art.source;
    }
    match theme.background {
        BackgroundKind::Solid => {}
        BackgroundKind::SoftGradient => art.ambient(800, 180, 1000, 540),
        BackgroundKind::AbstractArc => art.orbit(theme),
        BackgroundKind::AbstractLight => art.waves(theme),
        BackgroundKind::SubtleMaterial | BackgroundKind::Material => art.material(theme),
        BackgroundKind::Scenic => art.landscape(theme),
        BackgroundKind::Celestial => { art.orbit(theme); art.stars(theme, 50); if matches!(theme.id, 29 | 47 | 81) { art.moon(theme); } }
        BackgroundKind::Geometric => art.geometric(theme),
        BackgroundKind::Seasonal => { art.ambient(800, 1080, 1100, 360); if theme.id == 81 { art.moon(theme); } }
        BackgroundKind::Companion => { art.ambient(1400, 980, 550, 300); if theme.id == 95 { art.orbit(theme); } }
    }
    art.seasonal(theme);
    art.lights(theme);
    art.cat(theme);
    art.source.push_str("</svg>");
    art.source
}

fn preview_bitmap(theme: &Theme, width: usize, height: usize) -> Result<crate::image::Bitmap, String> {
    // This is a standalone static SVG, not an SVG DOM with computed geometry.
    // Set only its output dimensions; the original viewBox keeps scene geometry.
    let svg = scene_svg(theme, width.clamp(1, 512), height.clamp(1, 320));
    crate::image::decode_checked(svg.as_bytes(), &|| Ok(()))
}

/// Percent encoding keeps SVG fragments and quotes inside one CSS data image.
/// Source comes only from the typed first-party registry and this module.
pub(crate) fn home_data_uri(theme: &Theme) -> String {
    let svg = home_svg(theme);
    let mut uri = String::with_capacity(svg.len() * 2);
    uri.push_str("data:image/svg+xml,");
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for byte in svg.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            uri.push(byte as char);
        } else {
            uri.push('%');
            uri.push(HEX[(byte >> 4) as usize] as char);
            uri.push(HEX[(byte & 15) as usize] as char);
        }
    }
    uri
}

struct Preview {
    key: (u16, usize, usize),
    bitmap: Arc<crate::image::Bitmap>,
}

/// Paint only a scene; the picker supplies its own readable browser controls.
/// At most 24 scaled rasters are retained, each no larger than 512x320 pixels.
pub(crate) fn paint_preview(canvas: &mut Canvas, rect: (i32, i32, i32, i32), theme: &Theme, decorations: bool) {
    let (x, y, w, h) = rect;
    if w <= 0 || h <= 0 { return; }
    canvas.fill_rect(x, y, w, h, theme.palette.background);
    if !decorations { return; }
    let width = (w as usize).clamp(1, 512);
    let height = (h as usize).clamp(1, 320);
    let key = (theme.id, width, height);
    static CACHE: OnceLock<Mutex<VecDeque<Preview>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(VecDeque::new()));
    let cached = {
        let mut cache = cache.lock().unwrap_or_else(|poison| poison.into_inner());
        cache.iter().position(|entry| entry.key == key).and_then(|at| cache.remove(at)).map(|entry| {
            let bitmap = entry.bitmap.clone();
            cache.push_back(entry);
            bitmap
        })
    };
    let bitmap = match cached {
        Some(bitmap) => bitmap,
        None => {
            let Ok(bitmap) = preview_bitmap(theme, width, height) else { return; };
            let bitmap = Arc::new(bitmap);
            let mut cache = cache.lock().unwrap_or_else(|poison| poison.into_inner());
            if cache.len() >= PREVIEW_ENTRIES { cache.pop_front(); }
            cache.push_back(Preview { key, bitmap: bitmap.clone() });
            bitmap
        }
    };
    canvas.image(x, y, w, h, &bitmap);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_theme_art_is_passive_bounded_and_decodes_in_the_first_party_renderer() {
        let export = std::env::var_os("CHEZCAT_THEME_ART_EXPORT").map(std::path::PathBuf::from);
        let assets = export.clone().unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("pages/theme-assets"));
        if export.is_some() { std::fs::create_dir_all(&assets).unwrap(); }
        for theme in crate::themes::ALL {
            let svg = home_svg(theme);
            assert!(svg.len() < 128 * 1024, "{} artwork size", theme.id);
            assert!(!svg.contains("<script") && !svg.contains("<filter") && !svg.contains("href="));
            let asset = assets.join(format!("theme-{:03}.svg", theme.id));
            if export.is_some() { std::fs::write(&asset, &svg).unwrap(); }
            let bundled = std::fs::read_to_string(&asset)
                .unwrap_or_else(|error| panic!("theme {} bundled artwork {}: {error}", theme.id, asset.display()));
            assert_eq!(bundled, svg, "theme {} bundled artwork must match home_svg; regenerate explicitly after palette or recipe changes", theme.id);
            let bitmap = preview_bitmap(theme, 96, 60)
                .unwrap_or_else(|error| panic!("theme {}: {error}", theme.id));
            assert_eq!((bitmap.width, bitmap.height), (96, 60), "theme {}", theme.id);
            assert!(bitmap.pixels.iter().any(|pixel| pixel >> 24 != 0));
            let full = crate::image::decode_checked(bundled.as_bytes(), &|| Ok(()))
                .unwrap_or_else(|error| panic!("theme {} full-size homepage artwork: {error}", theme.id));
            let dimensions = if theme.id == crate::themes::DEFAULT_ID { (144, 144) } else { (WIDTH, HEIGHT) };
            assert_eq!((full.width, full.height), dimensions, "theme {} homepage dimensions", theme.id);
        }
    }

    #[test]
    fn data_image_round_trip_keeps_svg_fragments_and_exactly_one_companion_tail() {
        for id in [77, 79, 80, 86, 93, 94, 95, 96, 97, 98, 99, 100] {
            let theme = crate::themes::get(id);
            let svg = home_svg(theme);
            assert_eq!(svg.matches("id=\"cat-tail\"").count(), 1, "theme {id}");
            let uri = home_data_uri(theme);
            let prepared = crate::image_data::prepare(&uri).unwrap();
            assert_eq!(prepared.bytes(&|| Ok(())).unwrap(), svg.as_bytes());
        }
    }

    #[test]
    fn artwork_off_is_a_plain_palette_fill_and_observes_the_canvas_clip() {
        let theme = crate::themes::get(79);
        let mut canvas = Canvas::new(40, 30);
        canvas.fill_rect(0, 0, 40, 30, 0x123456);
        canvas.set_clip(Some(crate::paint::ClipRect::new(10, 10, 10, 10)));
        paint_preview(&mut canvas, (5, 5, 30, 20), theme, false);
        assert_eq!(canvas.pixels[0], 0x123456);
        assert_eq!(canvas.pixels[12 * 40 + 12], theme.palette.background);
        assert_eq!(canvas.pixels[22 * 40 + 12], 0x123456);
    }
}
