use crate::model::{CatMood, Human, OfficeCat, Spot, WorkState};
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use std::f32::consts::TAU;

const TW: f32 = 48.0;
const TH: f32 = 24.0;
const WALL_H: f32 = 112.0;
const PLAN_W: f32 = 22.0;
const PLAN_D: f32 = 16.0;

#[derive(Clone, Debug)]
pub struct Camera {
    pub zoom: f32,
    pub pan: Vec2,
}

impl Default for Camera {
    fn default() -> Self {
        Self { zoom: 1.0, pan: Vec2::ZERO }
    }
}

struct View {
    origin: Pos2,
    s: f32,
    ox: f32,
    oy: f32,
}

impl View {
    fn off(&self, dx: f32, dy: f32) -> View {
        View { origin: self.origin, s: self.s, ox: self.ox + dx, oy: self.oy + dy }
    }
}

fn iso(v: &View, x: f32, y: f32, z: f32) -> Pos2 {
    let x = x + v.ox;
    let y = y + v.oy;
    Pos2::new(
        v.origin.x + (x - y) * TW * 0.5 * v.s,
        v.origin.y + (x + y) * TH * 0.5 * v.s - z * v.s,
    )
}

fn col(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn shade(rgb: [u8; 3], f: f32) -> Color32 {
    Color32::from_rgb(
        (rgb[0] as f32 * f).clamp(0.0, 255.0) as u8,
        (rgb[1] as f32 * f).clamp(0.0, 255.0) as u8,
        (rgb[2] as f32 * f).clamp(0.0, 255.0) as u8,
    )
}

fn shade_c(c: Color32, f: f32) -> Color32 {
    Color32::from_rgb(
        (c.r() as f32 * f).clamp(0.0, 255.0) as u8,
        (c.g() as f32 * f).clamp(0.0, 255.0) as u8,
        (c.b() as f32 * f).clamp(0.0, 255.0) as u8,
    )
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
    )
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

fn blend(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    Pos2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn bilerp(q: &[Pos2; 4], u: f32, v: f32) -> Pos2 {
    blend(blend(q[0], q[1], u), blend(q[3], q[2], u), v)
}

fn quad(p: &egui::Painter, pts: [Pos2; 4], fill: Color32) {
    p.add(egui::epaint::Shape::convex_polygon(pts.to_vec(), fill, Stroke::NONE));
}

fn polyline(p: &egui::Painter, pts: &[Pos2], stroke: Stroke) {
    if pts.len() > 1 {
        p.add(egui::epaint::Shape::line(pts.to_vec(), stroke));
    }
}

fn ellipse(p: &egui::Painter, center: Pos2, rx: f32, ry: f32, fill: Color32) {
    p.add(egui::epaint::Shape::ellipse_filled(center, Vec2::new(rx, ry), fill));
}

fn shadow(p: &egui::Painter, v: &View, x: f32, y: f32, w: f32, d: f32) {
    let c = iso(v, x + w * 0.5, y + d * 0.5, 0.0) + vec2(4.0 * v.s, 3.0 * v.s);
    let rx = (w + d) * TW * 0.21 * v.s;
    let ry = (w + d) * TH * 0.15 * v.s;
    ellipse(p, c, rx, ry, rgba(10, 10, 18, 42));
    ellipse(p, c, rx * 0.68, ry * 0.68, rgba(10, 10, 18, 40));
}

fn iso_rect(p: &egui::Painter, v: &View, x0: f32, y0: f32, x1: f32, y1: f32, z: f32, fill: Color32) {
    quad(
        p,
        [iso(v, x0, y0, z), iso(v, x1, y0, z), iso(v, x1, y1, z), iso(v, x0, y1, z)],
        fill,
    );
}

fn box3(p: &egui::Painter, v: &View, x: f32, y: f32, z: f32, w: f32, d: f32, h: f32, base: [u8; 3]) {
    let top = shade(base, 1.10);
    let front = shade(base, 0.81);
    let right = shade(base, 0.62);
    let b = iso(v, x + w, y, z + h);
    let c = iso(v, x + w, y + d, z + h);
    let bf = iso(v, x + w, y, z);
    let cf = iso(v, x + w, y + d, z);
    quad(p, [b, c, cf, bf], right);
    let a = iso(v, x, y, z + h);
    let e = iso(v, x, y + d, z + h);
    let ef = iso(v, x, y + d, z);
    let af = iso(v, x, y, z);
    quad(p, [a, e, ef, af], front);
    quad(p, [a, b, c, e], top);
    p.line_segment([a, e], Stroke::new(1.0 * v.s, rgba(255, 255, 255, 30)));
}

#[derive(Clone, Copy)]
enum Wall {
    Back,
    Left,
}

fn wall_pt(v: &View, wall: Wall, a: f32, z: f32) -> Pos2 {
    match wall {
        Wall::Back => iso(v, a, 0.0, z),
        Wall::Left => iso(v, 0.0, a, z),
    }
}

fn wall_quad(v: &View, wall: Wall, a0: f32, a1: f32, z0: f32, z1: f32) -> [Pos2; 4] {
    [
        wall_pt(v, wall, a0, z0),
        wall_pt(v, wall, a1, z0),
        wall_pt(v, wall, a1, z1),
        wall_pt(v, wall, a0, z1),
    ]
}

fn wall_gradient(
    p: &egui::Painter,
    v: &View,
    wall: Wall,
    a0: f32,
    a1: f32,
    z0: f32,
    z1: f32,
    bottom: Color32,
    top: Color32,
    steps: usize,
) {
    let n = steps.max(2);
    for i in 0..n {
        let u0 = i as f32 / n as f32;
        let u1 = (i + 1) as f32 / n as f32;
        let za = z0 + (z1 - z0) * u0;
        let zb = z0 + (z1 - z0) * u1;
        let c = mix(bottom, top, (u0 + u1) * 0.5);
        quad(p, wall_quad(v, wall, a0, a1, za, zb), c);
    }
}

fn plank_fill(x: i32, y: i32) -> Color32 {
    let n = hash2(x, y * 3 + 1);
    let base: [u8; 3] = match (x + y).rem_euclid(4) {
        0 => [156, 116, 82],
        1 => [146, 108, 76],
        2 => [160, 120, 86],
        _ => [140, 104, 74],
    };
    shade(base, 0.94 + n * 0.12)
}

fn draw_floor(p: &egui::Painter, v: &View) {
    let c = iso(v, PLAN_W * 0.5, PLAN_D * 0.5, 0.0) + vec2(12.0 * v.s, 28.0 * v.s);
    ellipse(p, c, 520.0 * v.s, 205.0 * v.s, rgba(6, 8, 16, 80));
    ellipse(p, c, 370.0 * v.s, 140.0 * v.s, rgba(6, 8, 16, 80));

    quad(
        p,
        [
            iso(v, 0.0, PLAN_D, 0.0),
            iso(v, PLAN_W, PLAN_D, 0.0),
            iso(v, PLAN_W, PLAN_D, -10.0),
            iso(v, 0.0, PLAN_D, -10.0),
        ],
        shade([112, 80, 58], 0.92),
    );
    quad(
        p,
        [
            iso(v, PLAN_W, 0.0, 0.0),
            iso(v, PLAN_W, PLAN_D, 0.0),
            iso(v, PLAN_W, PLAN_D, -10.0),
            iso(v, PLAN_W, 0.0, -10.0),
        ],
        shade([96, 68, 48], 0.86),
    );
    polyline(
        p,
        &[iso(v, 0.0, PLAN_D, -10.0), iso(v, PLAN_W, PLAN_D, -10.0), iso(v, PLAN_W, 0.0, -10.0)],
        Stroke::new(1.4 * v.s, rgba(60, 40, 30, 160)),
    );

    for y in 0..PLAN_D as i32 {
        for x in 0..PLAN_W as i32 {
            let xf = x as f32;
            let yf = y as f32;
            quad(
                p,
                [
                    iso(v, xf, yf, 0.0),
                    iso(v, xf + 1.0, yf, 0.0),
                    iso(v, xf + 1.0, yf + 1.0, 0.0),
                    iso(v, xf, yf + 1.0, 0.0),
                ],
                plank_fill(x, y),
            );
            polyline(
                p,
                &[iso(v, xf, yf + 1.0, 0.05), iso(v, xf + 1.0, yf + 1.0, 0.05)],
                Stroke::new(0.7 * v.s, rgba(52, 36, 26, 80)),
            );
            if (x + y * 2) % 3 == 0 {
                polyline(
                    p,
                    &[iso(v, xf, yf, 0.05), iso(v, xf, yf + 1.0, 0.05)],
                    Stroke::new(0.7 * v.s, rgba(52, 36, 26, 70)),
                );
            }
            if hash2(x, y) > 0.93 {
                let k = iso(v, xf + 0.35, yf + 0.55, 0.06);
                ellipse(p, k, 1.3 * v.s, 0.7 * v.s, rgba(74, 50, 34, 70));
            }
        }
    }

    quad(
        p,
        [
            iso(v, 0.0, 0.0, 0.0),
            iso(v, PLAN_W, 0.0, 0.0),
            iso(v, PLAN_W, PLAN_D, 0.0),
            iso(v, 0.0, PLAN_D, 0.0),
        ],
        rgba(20, 14, 10, 0),
    );
    polyline(
        p,
        &[
            iso(v, 0.0, 0.0, 0.08),
            iso(v, PLAN_W, 0.0, 0.08),
            iso(v, PLAN_W, PLAN_D, 0.08),
            iso(v, 0.0, PLAN_D, 0.08),
            iso(v, 0.0, 0.0, 0.08),
        ],
        Stroke::new(1.2 * v.s, rgba(70, 48, 34, 120)),
    );
}

fn draw_rug(
    p: &egui::Painter,
    v: &View,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    base: [u8; 3],
    border: [u8; 3],
    bands: bool,
) {
    let z = 0.5;
    iso_rect(p, v, x0, y0, x1, y1, z, shade(border, 1.05));
    let m = 0.16;
    iso_rect(p, v, x0 + m, y0 + m, x1 - m, y1 - m, z + 0.04, shade(base, 1.0));
    if bands {
        let h = (y1 - y0) * 0.16;
        iso_rect(p, v, x0 + m, y0 + m + h, x1 - m, y0 + m + h + 0.16, z + 0.06, shade(border, 0.94));
        iso_rect(p, v, x0 + m, y1 - m - h - 0.16, x1 - m, y1 - m - h, z + 0.06, shade(border, 0.94));
    }
    iso_rect(p, v, x0 + m + 0.12, y0 + m + 0.12, x1 - m - 0.12, y1 - m - 0.12, z + 0.02, rgba(255, 255, 255, 0));
    let fringe = shade(border, 0.9);
    let n = ((x1 - x0) / 0.22) as i32;
    for i in 0..n {
        let x = x0 + m + i as f32 * 0.22;
        p.line_segment([iso(v, x, y1 - m * 0.35, z + 0.03), iso(v, x, y1 - m, z + 0.03)], Stroke::new(0.8 * v.s, alpha(fringe, 150)));
    }
    let n = ((y1 - y0) / 0.22) as i32;
    for i in 0..n {
        let y = y0 + m + i as f32 * 0.22;
        p.line_segment([iso(v, x1 - m * 0.35, y, z + 0.03), iso(v, x1 - m, y, z + 0.03)], Stroke::new(0.8 * v.s, alpha(fringe, 150)));
    }
}

fn wall_window(
    p: &egui::Painter,
    v: &View,
    wall: Wall,
    a0: f32,
    a1: f32,
    z0: f32,
    z1: f32,
    golden: bool,
) {
    let q = wall_quad(v, wall, a0, a1, z0, z1);
    let steps = 12;
    for i in 0..steps {
        let u0 = i as f32 / steps as f32;
        let u1 = (i + 1) as f32 / steps as f32;
        let pale = if golden { col([250, 216, 172]) } else { col([208, 224, 234]) };
        let deep = if golden { col([84, 118, 158]) } else { col([56, 88, 128]) };
        let c = mix(pale, deep, u0);
        quad(
            p,
            [
                bilerp(&q, 0.0, u0),
                bilerp(&q, 1.0, u0),
                bilerp(&q, 1.0, u1),
                bilerp(&q, 0.0, u1),
            ],
            c,
        );
    }
    let city = col([62, 76, 102]);
    for (u0, u1, h) in [
        (0.03, 0.14, 0.30),
        (0.14, 0.25, 0.20),
        (0.25, 0.37, 0.36),
        (0.37, 0.45, 0.24),
        (0.56, 0.68, 0.31),
        (0.68, 0.81, 0.19),
        (0.81, 0.96, 0.38),
    ] {
        quad(
            p,
            [
                bilerp(&q, u0, 0.0),
                bilerp(&q, u1, 0.0),
                bilerp(&q, u1, h),
                bilerp(&q, u0, h),
            ],
            alpha(city, 215),
        );
    }
    for (cu, cv, r) in [(0.24, 0.80, 9.0), (0.30, 0.84, 7.0), (0.72, 0.71, 11.0), (0.79, 0.75, 8.0)] {
        let c = bilerp(&q, cu, cv);
        ellipse(p, c, r * v.s, r * 0.45 * v.s, rgba(255, 250, 240, 90));
    }
    if golden {
        let s = bilerp(&q, 0.76, 0.86);
        ellipse(p, s, 12.0 * v.s, 12.0 * v.s, rgba(255, 236, 190, 26));
        p.circle_filled(s, 5.4 * v.s, rgba(255, 244, 210, 225));
    }
    quad(
        p,
        [
            bilerp(&q, 0.10, 0.10),
            bilerp(&q, 0.32, 0.10),
            bilerp(&q, 0.64, 0.92),
            bilerp(&q, 0.44, 0.92),
        ],
        rgba(255, 255, 255, 20),
    );
    let frame = col([62, 66, 84]);
    polyline(p, &[q[0], q[1], q[2], q[3], q[0]], Stroke::new(2.6 * v.s, frame));
    polyline(p, &[bilerp(&q, 0.5, 0.0), bilerp(&q, 0.5, 1.0)], Stroke::new(1.5 * v.s, frame));
    polyline(p, &[bilerp(&q, 0.0, 0.64), bilerp(&q, 1.0, 0.64)], Stroke::new(1.5 * v.s, frame));
    match wall {
        Wall::Back => box3(p, v, a0 - 0.16, -0.02, z0 - 2.8, (a1 - a0) + 0.32, 0.34, 2.8, [188, 182, 168]),
        Wall::Left => box3(p, v, -0.02, a0 - 0.16, z0 - 2.8, 0.34, (a1 - a0) + 0.32, 2.8, [188, 182, 168]),
    }
}

fn wall_art(
    p: &egui::Painter,
    v: &View,
    wall: Wall,
    a0: f32,
    a1: f32,
    z0: f32,
    z1: f32,
    art: [u8; 3],
    kind: u8,
) {
    let q = wall_quad(v, wall, a0, a1, z0, z1);
    quad(
        p,
        [
            bilerp(&q, 0.0, 0.0),
            bilerp(&q, 1.0, 0.0),
            bilerp(&q, 1.0, 1.0),
            bilerp(&q, 0.0, 1.0),
        ],
        col([52, 54, 68]),
    );
    let inner = [
        bilerp(&q, 0.07, 0.07),
        bilerp(&q, 0.93, 0.07),
        bilerp(&q, 0.93, 0.93),
        bilerp(&q, 0.07, 0.93),
    ];
    quad(p, inner, shade(art, 0.94));
    let c = bilerp(&q, 0.5, 0.5);
    match kind % 3 {
        0 => {
            ellipse(p, c + vec2(-7.0 * v.s, -3.0 * v.s), 9.0 * v.s, 9.0 * v.s, alpha(col([250, 238, 214]), 190));
            ellipse(p, c + vec2(2.0 * v.s, 3.0 * v.s), 6.0 * v.s, 6.0 * v.s, alpha(shade(art, 1.35), 190));
        }
        1 => {
            for i in 0..3 {
                let y = c.y - 6.0 * v.s + i as f32 * 5.2 * v.s;
                p.line_segment(
                    [Pos2::new(c.x - 12.0 * v.s, y), Pos2::new(c.x + 12.0 * v.s, y - 2.0 * v.s)],
                    Stroke::new(2.0 * v.s, alpha(shade(art, 1.5), 150)),
                );
            }
        }
        _ => {
            p.add(egui::epaint::Shape::convex_polygon(
                vec![
                    c + vec2(-12.0 * v.s, 8.0 * v.s),
                    c + vec2(-2.0 * v.s, -10.0 * v.s),
                    c + vec2(12.0 * v.s, 8.0 * v.s),
                ],
                alpha(shade(art, 1.4), 170),
                Stroke::NONE,
            ));
        }
    }
}

fn draw_wall_decor(p: &egui::Painter, v: &View, t: f32) {
    let back0 = col([76, 82, 106]);
    let back1 = col([120, 130, 162]);
    wall_gradient(p, v, Wall::Back, 0.0, PLAN_W, 0.0, WALL_H, back0, back1, 20);
    let left0 = col([66, 72, 94]);
    let left1 = col([112, 122, 152]);
    wall_gradient(p, v, Wall::Left, 0.0, PLAN_D, 0.0, WALL_H, left0, left1, 20);

    for (wall, a0, a1) in [(Wall::Back, 0.0, PLAN_W), (Wall::Left, 0.0, PLAN_D)] {
        quad(p, wall_quad(v, wall, a0, a1, 0.0, 5.5), col([56, 60, 80]));
        polyline(
            p,
            &[wall_pt(v, wall, a0, 5.5), wall_pt(v, wall, a1, 5.5)],
            Stroke::new(1.2 * v.s, rgba(255, 255, 255, 22)),
        );
        quad(p, wall_quad(v, wall, a0, a1, WALL_H - 4.0, WALL_H), rgba(255, 255, 255, 10));
    }
    polyline(
        p,
        &[iso(v, 0.0, 0.0, 0.0), iso(v, 0.0, 0.0, WALL_H)],
        Stroke::new(1.4 * v.s, rgba(255, 255, 255, 26)),
    );

    wall_window(p, v, Wall::Back, 0.9, 6.5, 30.0, 96.0, true);
    wall_window(p, v, Wall::Back, 8.0, 12.6, 30.0, 96.0, true);
    wall_window(p, v, Wall::Left, 10.8, 14.3, 28.0, 92.0, false);

    for x in [7.2, 12.9, 16.0] {
        polyline(
            p,
            &[wall_pt(v, Wall::Back, x, 5.5), wall_pt(v, Wall::Back, x, WALL_H - 4.0)],
            Stroke::new(0.8 * v.s, rgba(255, 255, 255, 16)),
        );
    }

    let wb = wall_quad(v, Wall::Back, 13.2, 15.7, 42.0, 82.0);
    quad(
        p,
        [
            bilerp(&wb, 0.0, 0.0),
            bilerp(&wb, 1.0, 0.0),
            bilerp(&wb, 1.0, 1.0),
            bilerp(&wb, 0.0, 1.0),
        ],
        col([228, 232, 236]),
    );
    polyline(p, &[wb[0], wb[1], wb[2], wb[3], wb[0]], Stroke::new(2.0 * v.s, col([70, 74, 88])));
    for i in 0..4 {
        let y = bilerp(&wb, 0.12, 0.20 + i as f32 * 0.17);
        p.line_segment(
            [y, y + vec2((12.0 - i as f32 * 2.0) * v.s, 1.5 * v.s)],
            Stroke::new(1.2 * v.s, rgba(90, 110, 140, 170)),
        );
    }
    let notes = [col([245, 196, 96]), col([240, 128, 128]), col([120, 200, 190])];
    for i in 0..3 {
        let c = bilerp(&wb, 0.62 + (i % 2) as f32 * 0.18, 0.68 - (i / 2) as f32 * 0.16);
        let r = Rect::from_center_size(c, Vec2::new(7.0 * v.s, 6.0 * v.s));
        p.rect_filled(r, CornerRadius::same(1), notes[i]);
    }

    for (i, y) in [5.8f32, 7.4].iter().enumerate() {
        wall_art(p, v, Wall::Left, *y, *y + 1.3, 54.0, 76.0, [[236, 190, 140], [150, 190, 210]][i], i as u8);
    }

    let cl = wall_pt(v, Wall::Left, 4.2, 84.0);
    p.circle_filled(cl, 9.5 * v.s, col([48, 50, 64]));
    p.circle_filled(cl, 8.2 * v.s, col([244, 242, 232]));
    for i in 0..12 {
        let a = i as f32 / 12.0 * TAU;
        let r0 = 6.2 * v.s;
        let r1 = 7.4 * v.s;
        p.line_segment(
            [cl + vec2(a.cos() * r0, a.sin() * r0), cl + vec2(a.cos() * r1, a.sin() * r1)],
            Stroke::new(0.8 * v.s, col([110, 110, 120])),
        );
    }
    let ha = t * 0.25;
    let hb = t * 0.25 * 12.0;
    p.line_segment([cl, cl + vec2(ha.sin() * 4.6 * v.s, -ha.cos() * 4.6 * v.s)], Stroke::new(1.8 * v.s, col([44, 46, 58])));
    p.line_segment([cl, cl + vec2(hb.sin() * 3.2 * v.s, -hb.cos() * 3.2 * v.s)], Stroke::new(1.2 * v.s, col([80, 82, 96])));
    p.circle_filled(cl, 1.1 * v.s, col([40, 42, 54]));

    for i in 0..3 {
        let z0 = 66.0 + i as f32 * 9.0;
        let vent = wall_quad(v, Wall::Back, 16.3, 18.1, z0, z0 + 6.0);
        quad(
            p,
            [
                bilerp(&vent, 0.0, 0.0),
                bilerp(&vent, 1.0, 0.0),
                bilerp(&vent, 1.0, 1.0),
                bilerp(&vent, 0.0, 1.0),
            ],
            col([54, 58, 74]),
        );
        for k in 0..3 {
            polyline(
                p,
                &[bilerp(&vent, 0.06, 0.2 + k as f32 * 0.25), bilerp(&vent, 0.94, 0.2 + k as f32 * 0.25)],
                Stroke::new(1.0 * v.s, rgba(255, 255, 255, 20)),
            );
        }
    }

    let plaque = wall_quad(v, Wall::Back, 18.6, 19.9, 72.0, 84.0);
    quad(
        p,
        [
            bilerp(&plaque, 0.0, 0.0),
            bilerp(&plaque, 1.0, 0.0),
            bilerp(&plaque, 1.0, 1.0),
            bilerp(&plaque, 0.0, 1.0),
        ],
        col([38, 44, 60]),
    );
    polyline(
        p,
        &[plaque[0], plaque[1], plaque[2], plaque[3], plaque[0]],
        Stroke::new(1.0 * v.s, rgba(150, 174, 206, 90)),
    );
    p.text(
        bilerp(&plaque, 0.5, 0.52),
        Align2::CENTER_CENTER,
        "SERVER",
        FontId::monospace(6.2),
        rgba(150, 224, 220, 220),
    );
    p.circle_filled(bilerp(&plaque, 0.12, 0.5), 1.4 * v.s, col([110, 230, 160]));

    let sign = wall_pt(v, Wall::Left, 9.6, 100.0);
    p.text(sign + vec2(0.0, -2.0 * v.s), Align2::CENTER_CENTER, "MEOWFICE", FontId::monospace(11.0), rgba(246, 214, 150, 230));
    p.text(sign + vec2(0.0, 9.0 * v.s), Align2::CENTER_CENTER, "studio", FontId::monospace(6.5), rgba(214, 206, 226, 150));

    for (wall, a0, a1, inx, iny) in [
        (Wall::Back, 0.0, PLAN_W, 0.0, -0.42),
        (Wall::Left, 0.0, PLAN_D, -0.42, 0.0),
    ] {
        let cap = match wall {
            Wall::Back => [
                iso(v, a0, 0.0, WALL_H),
                iso(v, a1, 0.0, WALL_H),
                iso(v, a1 + inx, iny, WALL_H),
                iso(v, a0 + inx, iny, WALL_H),
            ],
            Wall::Left => [
                iso(v, 0.0, a0, WALL_H),
                iso(v, 0.0, a1, WALL_H),
                iso(v, inx, a1 + iny, WALL_H),
                iso(v, inx, a0 + iny, WALL_H),
            ],
        };
        quad(p, cap, col([104, 112, 140]));
        polyline(p, &[cap[0], cap[1]], Stroke::new(1.2 * v.s, rgba(176, 186, 214, 90)));
        polyline(p, &[cap[1], cap[2], cap[3], cap[0]], Stroke::new(1.0 * v.s, rgba(54, 58, 78, 190)));
    }
}

fn glass_wall(
    p: &egui::Painter,
    v: &View,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    z0: f32,
    z1: f32,
) {
    let q = [
        iso(v, x0, y0, z0),
        iso(v, x1, y1, z0),
        iso(v, x1, y1, z1),
        iso(v, x0, y0, z1),
    ];
    quad(p, q, rgba(150, 202, 224, 20));
    quad(
        p,
        [
            bilerp(&q, 0.52, 0.0),
            bilerp(&q, 0.74, 0.0),
            bilerp(&q, 0.34, 1.0),
            bilerp(&q, 0.18, 1.0),
        ],
        rgba(255, 255, 255, 11),
    );
    let metal = col([146, 154, 170]);
    polyline(p, &[q[0], q[1]], Stroke::new(2.2 * v.s, metal));
    polyline(p, &[q[3], q[2]], Stroke::new(2.2 * v.s, metal));
    let len = (x1 - x0).abs() + (y1 - y0).abs();
    let n = (len / 1.4).ceil().max(1.0) as i32;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let ax = x0 + (x1 - x0) * t;
        let ay = y0 + (y1 - y0) * t;
        polyline(
            p,
            &[iso(v, ax, ay, z0), iso(v, ax, ay, z1)],
            Stroke::new(1.6 * v.s, alpha(metal, 215)),
        );
    }
    quad(
        p,
        [
            iso(v, x0, y0, z0),
            iso(v, x1, y1, z0),
            iso(v, x1, y1, z0 + 3.5),
            iso(v, x0, y0, z0 + 3.5),
        ],
        rgba(66, 72, 88, 120),
    );
}

fn draw_glass(p: &egui::Painter, v: &View) {
    glass_wall(p, v, 15.15, 0.9, 15.15, 5.8, 0.0, 56.0);
    glass_wall(p, v, 15.15, 5.8, 20.2, 5.8, 0.0, 56.0);
    glass_wall(p, v, 14.05, 9.5, 14.05, 11.9, 0.0, 52.0);
    glass_wall(p, v, 14.05, 12.7, 14.05, 13.9, 0.0, 52.0);
    glass_wall(p, v, 14.05, 9.5, 19.75, 9.5, 0.0, 52.0);
}

fn draw_server(p: &egui::Painter, v: &View, t: f32) {
    let v = &v.off(4.6, 0.5);
    iso_rect(p, v, 10.7, 0.35, 15.62, 5.3, 0.45, col([62, 66, 84]));
    for i in 0..9 {
        let x = 10.7 + i as f32 * 0.55;
        p.line_segment(
            [iso(v, x, 0.35, 0.5), iso(v, x, 5.3, 0.5)],
            Stroke::new(0.8 * v.s, rgba(255, 255, 255, 14)),
        );
    }
    for r in 0..4 {
        let x = 11.15 + r as f32 * 1.1;
        let y = 0.9;
        shadow(p, v, x, y, 0.9, 0.95);
        box3(p, v, x, y, 0.0, 0.9, 0.95, 62.0, [50, 54, 70]);
        for row in 0..6 {
            let z0 = 9.0 + row as f32 * 8.3;
            let fq = [
                iso(v, x + 0.07, y + 0.955, z0),
                iso(v, x + 0.83, y + 0.955, z0),
                iso(v, x + 0.83, y + 0.955, z0 + 6.6),
                iso(v, x + 0.07, y + 0.955, z0 + 6.6),
            ];
            quad(p, fq, col([40, 44, 58]));
            for k in 0..3 {
                polyline(
                    p,
                    &[
                        bilerp(&fq, 0.05, 0.2 + k as f32 * 0.24),
                        bilerp(&fq, 0.5, 0.2 + k as f32 * 0.24),
                    ],
                    Stroke::new(0.9 * v.s, rgba(255, 255, 255, 18)),
                );
                let phase = (r * 5 + row * 3 + k) as f32;
                let on = (t * 2.2 + phase).sin() > -0.25;
                let led = bilerp(&fq, 0.66 + k as f32 * 0.1, 0.55);
                let c = if (r + row + k) % 4 == 0 { col([255, 186, 96]) } else { col([96, 232, 154]) };
                p.circle_filled(led, 1.25 * v.s, if on { c } else { rgba(30, 40, 52, 190) });
            }
        }
        box3(p, v, x - 0.03, y - 0.03, 62.0, 0.96, 1.01, 1.8, [30, 32, 44]);
        quad(
            p,
            [
                iso(v, x + 0.07, y + 0.93, 57.0),
                iso(v, x + 0.83, y + 0.93, 57.0),
                iso(v, x + 0.83, y + 0.93, 60.0),
                iso(v, x + 0.07, y + 0.93, 60.0),
            ],
            rgba(255, 255, 255, 16),
        );
    }
    box3(p, v, 10.95, 4.3, 56.0, 4.75, 0.22, 1.4, [44, 48, 62]);
    for i in 0..9 {
        let x = 11.0 + i as f32 * 0.52;
        p.line_segment(
            [iso(v, x, 4.3, 57.4), iso(v, x, 4.3, 62.0)],
            Stroke::new(1.0 * v.s, rgba(40, 42, 54, 200)),
        );
    }
    shadow(p, v, 14.5, 3.4, 0.85, 0.85);
    box3(p, v, 14.5, 3.4, 0.0, 0.85, 0.85, 32.0, [66, 72, 92]);
    for k in 0..4 {
        let z = 20.0 + k as f32 * 2.6;
        quad(
            p,
            [
                iso(v, 14.56, 4.25, z),
                iso(v, 15.29, 4.25, z),
                iso(v, 15.29, 4.25, z + 1.6),
                iso(v, 14.56, 4.25, z + 1.6),
            ],
            rgba(20, 24, 34, 170),
        );
    }
    p.circle_filled(iso(v, 14.92, 4.26, 25.0), 1.5 * v.s, col([90, 230, 160]));
    let g = iso(v, 12.9, 4.15, 0.6);
    ellipse(p, g, 95.0 * v.s, 34.0 * v.s, rgba(80, 220, 170, 12));
}

fn meeting_chair(p: &egui::Painter, v: &View, x: f32, y: f32, near_side: bool, tint: [u8; 3]) {
    shadow(p, v, x, y, 0.7, 0.65);
    let by = if near_side { y + 0.55 } else { y - 0.06 };
    if !near_side {
        box3(p, v, x, by, 9.0, 0.66, 0.14, 13.0, tint);
    }
    box3(p, v, x, y + 0.14, 9.0, 0.66, 0.55, 3.2, tint);
    if near_side {
        box3(p, v, x, by, 9.0, 0.66, 0.14, 13.0, tint);
    }
    let base = iso(v, x + 0.33, y + 0.42, 0.0);
    p.line_segment([base, iso(v, x + 0.33, y + 0.42, 8.6)], Stroke::new(1.8 * v.s, col([56, 58, 70])));
    ellipse(p, base, 7.0 * v.s, 3.2 * v.s, alpha(col([56, 58, 70]), 220));
}

fn draw_meeting(p: &egui::Painter, v: &View, t: f32) {
    let v = &v.off(4.5, 2.6);
    draw_rug(p, v, 10.0, 6.9, 15.25, 11.3, [74, 92, 124], [48, 60, 88], true);
    shadow(p, v, 11.35, 8.3, 3.55, 1.55);
    for (lx, ly) in [(11.55, 8.45), (14.6, 8.45), (11.55, 9.55), (14.6, 9.55)] {
        box3(p, v, lx, ly, 0.0, 0.16, 0.16, 24.0, [92, 66, 48]);
    }
    box3(p, v, 11.35, 8.3, 24.0, 3.55, 1.55, 2.8, [162, 122, 86]);
    for i in 0..3 {
        meeting_chair(p, v, 11.6 + i as f32 * 1.12, 7.83, false, [66, 88, 124]);
        meeting_chair(p, v, 11.6 + i as f32 * 1.12, 10.15, true, [88, 70, 112]);
    }

    box3(p, v, 12.2, 8.75, 26.8, 0.62, 0.42, 0.5, [58, 62, 76]);
    let laptop = [
        iso(v, 12.26, 9.17, 27.3),
        iso(v, 12.78, 9.17, 27.3),
        iso(v, 12.78, 9.17, 30.4),
        iso(v, 12.26, 9.17, 30.4),
    ];
    quad(p, laptop, col([30, 36, 54]));
    p.line_segment([laptop[0], laptop[3]], Stroke::new(1.0 * v.s, rgba(120, 210, 240, 180)));
    p.line_segment([laptop[1], laptop[2]], Stroke::new(1.0 * v.s, rgba(120, 210, 240, 180)));
    ellipse(p, iso(v, 12.5, 9.1, 27.5), 13.0 * v.s, 6.0 * v.s, rgba(110, 200, 255, 18));

    let papers = iso(v, 13.5, 8.62, 27.0);
    quad(
        p,
        [
            papers + vec2(-9.0 * v.s, 0.0),
            papers + vec2(1.0 * v.s, -4.5 * v.s),
            papers + vec2(11.0 * v.s, 0.0),
            papers + vec2(1.0 * v.s, 4.5 * v.s),
        ],
        col([238, 234, 222]),
    );
    for k in 0..3 {
        p.line_segment(
            [
                papers + vec2(-5.0 * v.s, -0.5 * v.s + k as f32 * 1.6 * v.s),
                papers + vec2(5.0 * v.s, -2.5 * v.s + k as f32 * 1.6 * v.s),
            ],
            Stroke::new(0.8 * v.s, col([150, 148, 146])),
        );
    }
    for (mx, my) in [(13.2, 9.25), (14.3, 8.85)] {
        let m = iso(v, mx, my, 27.0);
        ellipse(p, m, 3.0 * v.s, 1.6 * v.s, col([246, 246, 240]));
        p.line_segment([m, m + vec2(0.0, -3.4 * v.s)], Stroke::new(2.6 * v.s, col([238, 238, 232])));
    }
    let addr = iso(v, 14.5, 9.3, 27.0);
    box3(p, v, 14.42, 9.18, 27.0, 0.3, 0.24, 5.0, [72, 140, 110]);
    for k in 0..3 {
        ellipse(p, addr + vec2((k as f32 - 1.0) * 4.0 * v.s, -7.0 * v.s - (k % 2) as f32 * 2.0 * v.s), 5.0 * v.s, 3.4 * v.s, rgba(96, 186, 128, 200));
    }

    let tvx = 10.05;
    let tvy = 6.65;
    p.line_segment([iso(v, tvx, tvy, 0.0), iso(v, tvx, tvy, 30.0)], Stroke::new(2.4 * v.s, col([50, 52, 64])));
    ellipse(p, iso(v, tvx, tvy, 0.0), 9.0 * v.s, 4.2 * v.s, alpha(col([50, 52, 64]), 220));
    box3(p, v, tvx - 0.62, tvy, 30.0, 1.24, 0.16, 32.0, [34, 36, 48]);
    let screen = [
        iso(v, tvx - 0.55, tvy + 0.165, 32.0),
        iso(v, tvx + 0.55, tvy + 0.165, 32.0),
        iso(v, tvx + 0.55, tvy + 0.165, 58.0),
        iso(v, tvx - 0.55, tvy + 0.165, 58.0),
    ];
    quad(p, screen, col([24, 32, 48]));
    for k in 0..4 {
        let y = 38.0 + k as f32 * 5.0;
        let w = [0.78, 0.5, 0.62, 0.3][k];
        let c = if k == 0 { col([122, 210, 238]) } else { rgba(150, 200, 220, 150) };
        p.line_segment(
            [iso(v, tvx - 0.46, tvy + 0.17, y), iso(v, tvx - 0.46 + w, tvy + 0.17, y)],
            Stroke::new(2.0 * v.s, c),
        );
    }
    let bar = ((t * 0.5).sin() * 0.5 + 0.5) as f32;
    p.line_segment(
        [iso(v, tvx - 0.46, tvy + 0.17, 34.0), iso(v, tvx - 0.46 + bar * 0.9, tvy + 0.17, 34.0)],
        Stroke::new(1.4 * v.s, rgba(240, 160, 110, 210)),
    );
    ellipse(p, iso(v, tvx, tvy + 0.2, 45.0), 42.0 * v.s, 20.0 * v.s, rgba(90, 190, 230, 12));
}

fn draw_bookshelf(p: &egui::Painter, v: &View) {
    let v = &v.off(0.0, 2.6);
    let y0 = 6.25;
    shadow(p, v, 0.02, y0, 0.5, 1.75);
    box3(p, v, 0.02, y0, 0.0, 0.48, 1.75, 72.0, [104, 74, 52]);
    box3(p, v, -0.04, y0 - 0.04, 72.0, 0.58, 1.83, 2.2, [126, 92, 64]);
    let tints = [
        [186, 92, 78],
        [96, 142, 168],
        [226, 180, 106],
        [118, 158, 122],
        [170, 142, 190],
        [204, 202, 190],
    ];
    for row in 0..4 {
        let z = 9.0 + row as f32 * 15.5;
        quad(
            p,
            [
                iso(v, 0.51, y0 + 0.05, z),
                iso(v, 0.51, y0 + 1.7, z),
                iso(v, 0.51, y0 + 1.7, z + 1.1),
                iso(v, 0.51, y0 + 0.05, z + 1.1),
            ],
            rgba(60, 42, 30, 210),
        );
        let mut yy = y0 + 0.09;
        for b in 0..7 {
            let n = hash2(row * 13 + b, 7);
            let w = 0.12 + n * 0.1;
            let hh = 8.0 + hash2(row * 7 + b, 11) * 4.5;
            let c = tints[((row * 3 + b) as usize) % tints.len()];
            quad(
                p,
                [
                    iso(v, 0.515, yy, z + 1.2),
                    iso(v, 0.515, yy + w, z + 1.2),
                    iso(v, 0.515, yy + w, z + 1.2 + hh),
                    iso(v, 0.515, yy, z + 1.2 + hh),
                ],
                shade(c, 0.92 + n * 0.16),
            );
            yy += w + 0.035;
        }
    }
}

fn draw_reception(p: &egui::Painter, v: &View) {
    let v = &v.off(1.6, 2.6);
    shadow(p, v, 0.45, 6.3, 2.15, 1.0);
    box3(p, v, 0.45, 6.3, 0.0, 2.15, 1.0, 30.0, [178, 118, 92]);
    quad(
        p,
        [
            iso(v, 0.62, 7.305, 3.0),
            iso(v, 2.42, 7.305, 3.0),
            iso(v, 2.42, 7.305, 25.0),
            iso(v, 0.62, 7.305, 25.0),
        ],
        rgba(146, 90, 70, 220),
    );
    for sx in [0.98f32, 1.52, 2.06] {
        p.line_segment(
            [iso(v, sx, 7.306, 3.6), iso(v, sx, 7.306, 24.2)],
            Stroke::new(0.9 * v.s, rgba(104, 60, 46, 130)),
        );
        p.line_segment(
            [iso(v, sx + 0.03, 7.306, 3.6), iso(v, sx + 0.03, 7.306, 24.2)],
            Stroke::new(0.6 * v.s, rgba(214, 158, 124, 55)),
        );
    }
    p.line_segment(
        [iso(v, 0.62, 7.306, 24.4), iso(v, 2.42, 7.306, 24.4)],
        Stroke::new(0.9 * v.s, rgba(232, 184, 146, 90)),
    );
    p.line_segment(
        [iso(v, 0.62, 7.306, 3.1), iso(v, 2.42, 7.306, 3.1)],
        Stroke::new(1.2 * v.s, rgba(82, 48, 38, 150)),
    );
    p.text(
        iso(v, 1.52, 7.31, 18.0),
        Align2::CENTER_CENTER,
        "MEOWFICE",
        FontId::monospace(7.5),
        rgba(242, 220, 178, 225),
    );
    p.text(
        iso(v, 1.52, 7.31, 12.5),
        Align2::CENTER_CENTER,
        "reception",
        FontId::proportional(5.5),
        rgba(238, 206, 180, 170),
    );
    box3(p, v, 0.38, 6.22, 30.0, 2.3, 1.16, 2.2, [212, 182, 150]);
    box3(p, v, 0.95, 6.55, 32.2, 0.42, 0.18, 5.0, [52, 56, 70]);
    let monsc = [
        iso(v, 1.0, 6.74, 34.0),
        iso(v, 1.32, 6.74, 34.0),
        iso(v, 1.32, 6.74, 38.4),
        iso(v, 1.0, 6.74, 38.4),
    ];
    quad(p, monsc, col([36, 48, 64]));
    p.circle_filled(iso(v, 1.16, 6.75, 36.2), 2.6 * v.s, rgba(120, 208, 236, 120));
    let bg = iso(v, 2.1, 6.55, 32.2);
    ellipse(p, bg, 3.4 * v.s, 1.8 * v.s, col([90, 70, 58]));
    for k in 0..3 {
        ellipse(p, bg + vec2((k as f32 - 1.0) * 3.4 * v.s, -5.0 * v.s), 3.2 * v.s, 2.4 * v.s, rgba(96, 176, 116, 215));
    }
    let bell = iso(v, 1.82, 6.62, 34.4);
    p.circle_filled(bell, 2.4 * v.s, col([236, 198, 118]));
    p.circle_filled(bell + vec2(0.0, -1.2 * v.s), 1.0 * v.s, rgba(255, 246, 210, 230));
}

fn draw_cooler(p: &egui::Painter, v: &View) {
    let v = &v.off(0.3, 3.6);
    shadow(p, v, 0.6, 9.85, 0.5, 0.5);
    box3(p, v, 0.6, 9.85, 0.0, 0.5, 0.5, 23.0, [92, 142, 160]);
    box3(p, v, 0.58, 9.83, 23.0, 0.54, 0.54, 1.6, [176, 210, 220]);
    let b = iso(v, 0.85, 10.1, 24.6);
    p.line_segment([b, b + vec2(0.0, -4.0 * v.s)], Stroke::new(3.0 * v.s, rgba(170, 214, 226, 200)));
    ellipse(p, b + vec2(0.0, -11.0 * v.s), 6.0 * v.s, 7.5 * v.s, rgba(158, 214, 230, 205));
    ellipse(p, b + vec2(-2.0 * v.s, -12.5 * v.s), 2.0 * v.s, 3.4 * v.s, rgba(255, 255, 255, 110));
    let tap = iso(v, 0.85, 9.86, 16.0);
    p.circle_filled(tap, 1.6 * v.s, col([58, 64, 76]));
    p.circle_filled(tap, 0.8 * v.s, col([120, 200, 230]));
}

fn draw_credenza(p: &egui::Painter, v: &View) {
    let v = &v.off(1.5, 0.0);
    let s = v.s;
    let x = 2.18;
    let y = 0.33;
    let w = 3.3;
    let d = 0.62;
    let h = 21.0;
    shadow(p, v, x, y, w, d);
    for lx in [x + 0.08, x + w - 0.22] {
        p.line_segment(
            [iso(v, lx, y + d - 0.05, 0.0), iso(v, lx, y + d - 0.05, h - 1.0)],
            Stroke::new(1.2 * s, rgba(44, 30, 22, 150)),
        );
    }
    box3(p, v, x, y, 0.0, w, d, h, [116, 82, 58]);
    box3(p, v, x - 0.04, y - 0.03, h, w + 0.08, d + 0.06, 1.6, [152, 112, 78]);
    let panels = 3;
    for i in 0..panels {
        let px0 = x + 0.12 + i as f32 * (w - 0.24) / panels as f32;
        let px1 = px0 + (w - 0.24) / panels as f32 - 0.08;
        quad(
            p,
            [
                iso(v, px0, y + d + 0.004, 2.0),
                iso(v, px1, y + d + 0.004, 2.0),
                iso(v, px1, y + d + 0.004, h - 2.6),
                iso(v, px0, y + d + 0.004, h - 2.6),
            ],
            rgba(96, 66, 46, 120),
        );
        let hx = (px0 + px1) * 0.5;
        p.line_segment(
            [iso(v, hx - 0.11, y + d + 0.02, h - 4.6), iso(v, hx + 0.11, y + d + 0.02, h - 4.6)],
            Stroke::new(1.4 * s, rgba(224, 196, 152, 210)),
        );
    }
    let top = iso(v, x + w * 0.5, y + d * 0.5, h + 1.6);
    let lamp_base = top + vec2(0.0, 0.0);
    p.line_segment([lamp_base, lamp_base + vec2(0.0, -13.0 * s)], Stroke::new(1.3 * s, col([86, 88, 98])));
    quad(
        p,
        [
            lamp_base + vec2(-3.2 * s, -13.0 * s),
            lamp_base + vec2(3.2 * s, -13.0 * s),
            lamp_base + vec2(5.6 * s, -7.0 * s),
            lamp_base + vec2(-5.6 * s, -7.0 * s),
        ],
        col([240, 206, 146]),
    );
    ellipse(p, lamp_base + vec2(0.0, -6.0 * s), 13.0 * s, 6.0 * s, rgba(255, 212, 144, 26));
    let books: [[u8; 3]; 3] = [
        [168, 92, 78],
        [86, 132, 158],
        [212, 178, 104],
    ];
    for (i, c) in books.iter().enumerate() {
        let bx = x + w - 0.78 + i as f32 * 0.15;
        box3(p, v, bx, y + 0.16, h + 1.6, 0.14, 0.34, 6.2 + i as f32 * 0.9, *c);
    }
    let frame = iso(v, x + 0.42, y + 0.28, h + 1.6);
    p.rect_filled(
        Rect::from_center_size(frame, Vec2::new(10.0 * s, 8.0 * s)),
        CornerRadius::same(1),
        col([54, 56, 68]),
    );
    p.rect_filled(
        Rect::from_center_size(frame, Vec2::new(7.4 * s, 5.6 * s)),
        CornerRadius::same(1),
        col([206, 178, 140]),
    );
    ellipse(
        p,
        frame + vec2(-1.2 * s, 0.4 * s),
        2.4 * s,
        2.4 * s,
        rgba(246, 224, 186, 210),
    );
}

fn draw_printer(p: &egui::Painter, v: &View) {
    let v = &v.off(0.3, 2.4);
    let s = v.s;
    let x = 0.3;
    let y = 3.55;
    shadow(p, v, x, y, 0.88, 0.62);
    box3(p, v, x, y, 0.0, 0.88, 0.62, 13.0, [94, 98, 110]);
    for k in 0..2 {
        let z = 2.4 + k as f32 * 5.4;
        quad(
            p,
            [
                iso(v, x + 0.08, y + 0.625, z),
                iso(v, x + 0.8, y + 0.625, z),
                iso(v, x + 0.8, y + 0.625, z + 3.9),
                iso(v, x + 0.08, y + 0.625, z + 3.9),
            ],
            rgba(58, 62, 74, 170),
        );
        p.line_segment(
            [iso(v, x + 0.34, y + 0.63, z + 2.0), iso(v, x + 0.54, y + 0.63, z + 2.0)],
            Stroke::new(1.0 * s, rgba(214, 218, 228, 190)),
        );
    }
    box3(p, v, x + 0.03, y + 0.02, 13.0, 0.82, 0.58, 6.4, [202, 204, 198]);
    box3(p, v, x + 0.06, y - 0.02, 14.6, 0.76, 0.12, 2.4, [64, 68, 80]);
    let top = iso(v, x + 0.44, y + 0.31, 21.4);
    quad(
        p,
        [
            top + vec2(-0.46 * s, 0.0),
            top + vec2(0.46 * s, 0.0),
            top + vec2(0.3 * s, 2.6 * s),
            top + vec2(-0.3 * s, 2.6 * s),
        ],
        rgba(40, 44, 54, 200),
    );
    let paper = iso(v, x + 0.44, y + 0.04, 14.0);
    p.rect_filled(
        Rect::from_center_size(paper, Vec2::new(8.0 * s, 4.4 * s)),
        CornerRadius::same(1),
        col([246, 244, 236]),
    );
    p.circle_filled(iso(v, x + 0.74, y + 0.63, 17.4), 1.1 * s, col([118, 224, 152]));
    p.text(
        iso(v, x + 0.26, y + 0.63, 17.4),
        Align2::CENTER_CENTER,
        "PR",
        FontId::monospace(4.2),
        rgba(70, 74, 86, 210),
    );
}

fn draw_cat_room(p: &egui::Painter, v: &View, t: f32) {
    let base = v;
    let v = &v.off(0.3, 0.3);
    let s = v.s;
    draw_rug(p, v, 0.1, 0.28, 1.98, 1.84, [146, 108, 132], [204, 168, 182], false);
    shadow(p, v, 0.28, 0.36, 0.68, 0.68);
    box3(p, v, 0.28, 0.36, 0.0, 0.6, 0.6, 4.0, [168, 134, 104]);
    box3(p, v, 0.53, 0.61, 4.0, 0.1, 0.1, 28.0, [134, 100, 76]);
    box3(p, v, 0.35, 0.43, 30.0, 0.78, 0.78, 3.0, [196, 162, 124]);
    box3(p, v, 0.56, 0.64, 33.0, 0.1, 0.1, 18.0, [134, 100, 76]);
    box3(p, v, 0.38, 0.46, 49.0, 0.62, 0.62, 13.0, [188, 148, 118]);
    box3(p, v, 0.35, 0.43, 62.0, 0.68, 0.26, 2.0, [148, 110, 84]);
    quad(
        p,
        [
            iso(v, 0.48, 1.086, 51.0),
            iso(v, 0.9, 1.086, 51.0),
            iso(v, 0.9, 1.086, 57.0),
            iso(v, 0.48, 1.086, 57.0),
        ],
        col([48, 36, 38]),
    );
    let toy = iso(v, 0.69, 1.1, 62.0) + vec2(0.0, 8.0 * s);
    p.line_segment([iso(v, 0.69, 1.1, 62.0), toy], Stroke::new(0.7 * s, rgba(230, 220, 190, 180)));
    p.circle_filled(toy + vec2((t * 1.6).sin() * 1.4 * s, 0.0), 1.5 * s, col([228, 118, 128]));

    for (bx, by, tint) in [(1.38f32, 0.62f32, [206, 170, 182]), (0.62, 1.52, [176, 196, 206])] {
        ellipse(p, iso(v, bx, by, 0.55), 12.0 * s, 6.0 * s, shade(tint, 0.85));
        ellipse(p, iso(v, bx, by, 2.4), 10.2 * s, 5.0 * s, shade(tint, 1.08));
        ellipse(p, iso(v, bx - 0.05, by - 0.08, 2.9), 7.2 * s, 3.2 * s, rgba(250, 244, 232, 60));
    }

    let post = iso(v, 1.62, 1.2, 0.0);
    p.rect_filled(
        Rect::from_center_size(post + vec2(0.0, -8.0 * s), Vec2::new(8.0 * s, 16.0 * s)),
        CornerRadius::same(2),
        col([168, 138, 104]),
    );
    for k in 0..5 {
        let z = 4.0 + k as f32 * 4.0;
        quad(
            p,
            [
                iso(v, 1.53, 1.29, z),
                iso(v, 1.53, 1.31, z),
                iso(v, 1.53, 1.31, z + 2.4),
                iso(v, 1.53, 1.29, z + 2.4),
            ],
            rgba(122, 92, 68, 170),
        );
    }
    let basket = iso(v, 1.01, 1.6, 0.0);
    ellipse(p, basket, 6.4 * s, 4.2 * s, col([154, 116, 84]));
    ellipse(p, basket + vec2(0.0, -2.2 * s), 5.4 * s, 3.0 * s, col([96, 70, 54]));
    for (i, c) in [[232, 136, 140], [122, 186, 216], [236, 206, 120]].iter().enumerate() {
        p.circle_filled(basket + vec2((i as f32 - 1.0) * 3.6 * s, -4.4 * s - (i % 2) as f32 * 1.6 * s), 1.8 * s, col(*c));
    }

    for (i, bx) in [0.2f32, 0.44].iter().enumerate() {
        let b = iso(v, *bx, 1.72, 0.0);
        ellipse(p, b, 4.4 * s, 2.2 * s, col([214, 216, 220]));
        ellipse(p, b + vec2(0.0, -0.6 * s), 3.2 * s, 1.5 * s, if i == 0 { col([176, 128, 92]) } else { rgba(136, 196, 224, 180) });
    }

    let sign = wall_pt(base, Wall::Left, 1.35, 78.0);
    p.rect_filled(
        Rect::from_center_size(sign, Vec2::new(30.0, 15.0)),
        CornerRadius::same(3),
        rgba(196, 150, 174, 235),
    );
    p.text(
        sign,
        Align2::CENTER_CENTER,
        "CAT ROOM",
        FontId::monospace(5.2),
        rgba(44, 34, 44, 235),
    );
    ellipse(p, iso(v, 1.0, 1.0, 0.6), 70.0 * s, 32.0 * s, rgba(244, 190, 196, 12));
}

fn draw_pantry(p: &egui::Painter, v: &View, t: f32) {
    let v = &v.off(0.0, 3.6);
    let s = v.s;
    let x = 0.14;
    let y = 11.4;
    let w = 1.96;
    shadow(p, v, x, y, w, 0.55);
    box3(p, v, x, y, 0.0, w, 0.55, 19.0, [150, 108, 76]);
    box3(p, v, x - 0.04, y - 0.03, 19.0, w + 0.08, 0.6, 2.0, [206, 176, 138]);
    box3(p, v, x + 0.04, y + 0.51, 0.0, w - 0.08, 0.06, 17.0, [172, 126, 90]);
    for k in 0..4 {
        let px = x + 0.12 + k as f32 * 0.46;
        p.line_segment(
            [iso(v, px, y + 0.57, 2.0), iso(v, px, y + 0.57, 17.0)],
            Stroke::new(0.8 * s, rgba(96, 62, 46, 120)),
        );
    }

    box3(p, v, 0.24, y + 0.08, 21.0, 0.34, 0.3, 12.0, [62, 66, 78]);
    box3(p, v, 0.27, y + 0.11, 33.0, 0.28, 0.24, 2.0, [158, 158, 162]);
    ellipse(p, iso(v, 0.41, y + 0.42, 27.0), 2.6 * s, 1.6 * s, rgba(214, 158, 92, 220));
    let steam = iso(v, 0.41, y + 0.43, 34.0);
    for k in 0..2 {
        let ph = (t * 0.7 + k as f32 * 0.4) % 1.0;
        p.circle_filled(steam + vec2((k as f32 - 0.5) * 2.0 * s + ph * 1.2 * s, -ph * 5.0 * s), 0.9 * s, rgba(255, 255, 255, (60.0 * (1.0 - ph)) as u8));
    }
    p.rect_filled(
        Rect::from_center_size(iso(v, 0.92, y + 0.32, 21.4), Vec2::new(22.0 * s, 9.0 * s)),
        CornerRadius::same(1),
        col([82, 96, 104]),
    );
    p.rect_filled(
        Rect::from_center_size(iso(v, 0.92, y + 0.32, 21.4) + vec2(0.0, -0.8 * s), Vec2::new(16.0 * s, 4.0 * s)),
        CornerRadius::same(1),
        rgba(146, 192, 204, 190),
    );
    p.line_segment(
        [iso(v, 0.82, y + 0.3, 23.0), iso(v, 0.82, y + 0.3, 27.0)],
        Stroke::new(1.2 * s, col([196, 200, 204])),
    );
    p.line_segment(
        [iso(v, 0.82, y + 0.3, 27.0), iso(v, 0.9, y + 0.3, 27.0)],
        Stroke::new(1.2 * s, col([196, 200, 204])),
    );

    for (i, (cx, c)) in [(1.32f32, [196, 92, 82]), (1.56, [228, 186, 96]), (1.8, [126, 168, 118])].iter().enumerate() {
        let h = 5.0 + i as f32 * 1.4;
        box3(p, v, *cx, y + 0.12, 21.0, 0.16, 0.16, h, *c);
        box3(p, v, *cx - 0.01, y + 0.11, 21.0 + h, 0.18, 0.18, 1.0, [206, 190, 156]);
    }
    let bowl = iso(v, 1.1, y + 0.4, 21.0);
    ellipse(p, bowl, 5.6 * s, 2.6 * s, col([230, 222, 202]));
    for k in 0..3 {
        p.circle_filled(bowl + vec2((k as f32 - 1.0) * 2.6 * s, -1.8 * s - (k % 2) as f32 * 0.8 * s), 1.7 * s, [col([228, 148, 92]), col([198, 76, 72]), col([236, 200, 92])][k]);
    }

    for (i, sx) in [0.66f32, 1.4].iter().enumerate() {
        let seat = iso(v, *sx, 11.16, 13.0);
        p.line_segment([iso(v, *sx, 11.16, 0.0), iso(v, *sx, 11.16, 13.0)], Stroke::new(1.5 * s, col([70, 74, 86])));
        ellipse(p, iso(v, *sx, 11.16, 0.0), 5.4 * s, 2.4 * s, rgba(50, 52, 64, 190));
        ellipse(p, seat, 5.8 * s, 2.7 * s, if i == 0 { col([196, 136, 108]) } else { col([176, 190, 196]) });
    }

    shadow(p, v, 2.24, 11.3, 0.64, 0.6);
    box3(p, v, 2.24, 11.3, 0.0, 0.64, 0.6, 42.0, [214, 218, 214]);
    p.line_segment(
        [iso(v, 2.56, 11.9, 1.0), iso(v, 2.56, 11.9, 41.0)],
        Stroke::new(1.0 * s, rgba(120, 126, 132, 120)),
    );
    p.line_segment(
        [iso(v, 2.28, 11.905, 30.0), iso(v, 2.28, 11.905, 37.0)],
        Stroke::new(1.4 * s, col([124, 130, 136])),
    );
    p.line_segment(
        [iso(v, 2.34, 11.905, 30.0), iso(v, 2.34, 11.905, 37.0)],
        Stroke::new(1.4 * s, col([124, 130, 136])),
    );

    let lamp = iso(v, 1.12, 11.62, 58.0);
    p.line_segment([iso(v, 1.12, 11.62, 80.0), lamp], Stroke::new(0.9 * s, rgba(70, 66, 62, 200)));
    quad(
        p,
        [
            lamp + vec2(-6.0 * s, 0.0),
            lamp + vec2(6.0 * s, 0.0),
            lamp + vec2(10.0 * s, 9.0 * s),
            lamp + vec2(-10.0 * s, 9.0 * s),
        ],
        col([238, 202, 148]),
    );
    ellipse(p, iso(v, 1.12, 11.62, 21.0), 60.0 * s, 24.0 * s, rgba(255, 206, 142, 14));
    p.text(
        iso(v, 1.12, 11.97, 12.0),
        Align2::CENTER_CENTER,
        "PANTRY",
        FontId::monospace(5.6),
        rgba(240, 214, 176, 210),
    );
}

fn draw_gym(p: &egui::Painter, v: &View, t: f32) {
    let v = &v.off(2.2, 3.6);
    let s = v.s;
    let x0 = 3.02;
    let y0 = 10.42;
    let x1 = 4.8;
    let y1 = 11.88;
    iso_rect(p, v, x0, y0, x1, y1, 0.4, col([64, 88, 92]));
    iso_rect(p, v, x0 + 0.08, y0 + 0.08, x1 - 0.08, y1 - 0.08, 0.44, col([82, 112, 114]));
    for i in 0..5 {
        let y = y0 + 0.2 + i as f32 * 0.28;
        p.line_segment(
            [iso(v, x0 + 0.1, y, 0.46), iso(v, x1 - 0.1, y, 0.46)],
            Stroke::new(0.7 * s, rgba(46, 64, 66, 80)),
        );
    }

    shadow(p, v, 3.06, 10.5, 0.74, 1.2);
    box3(p, v, 3.06, 10.5, 0.5, 0.72, 1.2, 3.0, [64, 68, 80]);
    box3(p, v, 3.12, 10.62, 3.5, 0.6, 0.96, 1.0, [40, 44, 54]);
    p.line_segment(
        [iso(v, 3.12, 10.78, 3.8), iso(v, 3.72, 10.78, 3.8)],
        Stroke::new(1.2 * s, rgba(120, 200, 210, 150)),
    );
    for lx in [3.08f32, 3.76] {
        p.line_segment(
            [iso(v, lx, 11.62, 3.5), iso(v, lx, 11.62, 24.0)],
            Stroke::new(1.5 * s, col([108, 112, 124])),
        );
    }
    p.line_segment(
        [iso(v, 3.08, 11.62, 24.0), iso(v, 3.76, 11.62, 24.0)],
        Stroke::new(1.5 * s, col([108, 112, 124])),
    );
    box3(p, v, 3.24, 11.55, 24.0, 0.36, 0.14, 8.0, [44, 48, 60]);
    quad(
        p,
        [
            iso(v, 3.28, 11.55, 26.0),
            iso(v, 3.56, 11.55, 26.0),
            iso(v, 3.56, 11.55, 31.0),
            iso(v, 3.28, 11.55, 31.0),
        ],
        col([32, 52, 66]),
    );
    for k in 0..3 {
        p.line_segment(
            [iso(v, 3.3, 11.54, 27.0 + k as f32 * 1.2), iso(v, 3.5 - k as f32 * 0.04, 11.54, 27.0 + k as f32 * 1.2)],
            Stroke::new(0.5 * s, rgba(110, 206, 220, 200)),
        );
    }

    box3(p, v, 3.94, 10.46, 0.5, 0.8, 0.16, 9.0, [86, 90, 102]);
    box3(p, v, 3.94, 10.6, 0.5, 0.8, 0.1, 3.0, [66, 70, 82]);
    for i in 0..3 {
        let dx = 4.0 + i as f32 * 0.23;
        for (k, dz) in [7.0f32, 9.6].iter().enumerate() {
            let c = if k == 0 { [72, 76, 88] } else { [92, 96, 108] };
            box3(p, v, dx, 10.42, *dz, 0.18, 0.12, 1.4, c);
            p.line_segment(
                [iso(v, dx + 0.02, 10.54, *dz + 0.7), iso(v, dx + 0.16, 10.54, *dz + 0.7)],
                Stroke::new(1.2 * s, col([140, 144, 156])),
            );
        }
    }

    box3(p, v, 3.96, 11.16, 11.0, 0.7, 0.34, 2.0, [58, 62, 74]);
    box3(p, v, 3.98, 11.18, 13.0, 0.66, 0.3, 2.2, [112, 116, 128]);
    for lx in [4.0f32, 4.62] {
        p.line_segment(
            [iso(v, lx, 11.45, 0.5), iso(v, lx, 11.45, 11.0)],
            Stroke::new(1.4 * s, col([72, 76, 88])),
        );
    }

    let mat = iso(v, 4.34, 11.78, 0.5);
    ellipse(p, mat, 7.2 * s, 3.2 * s, col([136, 92, 152]));
    ellipse(p, mat + vec2(0.0, -2.8 * s), 7.2 * s, 3.2 * s, col([168, 118, 184]));
    p.circle_filled(mat + vec2(0.0, -4.0 * s), 1.8 * s, rgba(230, 204, 236, 190));
    let kb = iso(v, 3.86, 11.82, 0.5);
    ellipse(p, kb, 3.8 * s, 2.2 * s, col([54, 58, 70]));
    p.circle_filled(kb + vec2(0.0, -2.4 * s), 2.4 * s, col([66, 70, 84]));

    if (t * 0.4).sin() > -0.4 {
        p.text(
            iso(v, 3.86, 11.2, 6.0),
            Align2::CENTER_CENTER,
            "GYM",
            FontId::monospace(5.0),
            rgba(196, 232, 226, 120),
        );
    }
}

fn draw_couch(p: &egui::Painter, v: &View, x: f32, y: f32) {
    let fab = [186, 104, 82];
    let fab_d = [150, 82, 66];
    let cream = [232, 216, 188];
    shadow(p, v, x, y, 2.9, 1.3);
    for (lx, ly) in [(x + 0.12, y + 0.12), (x + 2.62, y + 0.12), (x + 0.12, y + 1.05), (x + 2.62, y + 1.05)] {
        box3(p, v, lx, ly, 0.0, 0.14, 0.14, 5.0, [84, 60, 44]);
    }
    box3(p, v, x, y, 4.6, 2.86, 1.2, 7.4, fab_d);
    for i in 0..3 {
        box3(p, v, x + 0.13 + i as f32 * 0.88, y + 0.4, 12.0, 0.8, 0.7, 3.2, cream);
    }
    box3(p, v, x, y, 12.0, 2.86, 0.34, 17.0, fab);
    for i in 0..3 {
        box3(p, v, x + 0.15 + i as f32 * 0.88, y + 0.28, 13.0, 0.78, 0.18, 12.0, [196, 116, 92]);
    }
    box3(p, v, x, y + 0.18, 12.0, 0.22, 0.98, 11.0, fab_d);
    box3(p, v, x + 2.64, y + 0.18, 12.0, 0.22, 0.98, 11.0, fab_d);
    box3(p, v, x + 0.34, y + 0.4, 16.2, 0.52, 0.2, 7.2, [86, 146, 146]);
    box3(p, v, x + 1.9, y + 0.4, 16.2, 0.48, 0.2, 6.4, [228, 196, 132]);
    p.line_segment(
        [iso(v, x + 1.42, y + 0.19, 18.0), iso(v, x + 1.42, y + 0.19, 26.0)],
        Stroke::new(0.8 * v.s, rgba(255, 255, 255, 30)),
    );
}

fn draw_round_table(p: &egui::Painter, v: &View, cx: f32, cy: f32, r: f32, z: f32, tint: [u8; 3]) {
    for i in 0..3 {
        let a = i as f32 / 3.0 * TAU + 0.6;
        let bx = cx + a.cos() * r * 0.55;
        let by = cy + a.sin() * r * 0.55;
        p.line_segment(
            [iso(v, bx, by, 0.0), iso(v, bx, by, z)],
            Stroke::new(1.6 * v.s, shade(tint, 0.55)),
        );
    }
    let c = iso(v, cx, cy, z);
    ellipse(p, c, r * TW * 0.5 * v.s, r * TH * 0.5 * v.s, shade(tint, 1.06));
    let mut rim = Vec::with_capacity(26);
    for i in 0..=24 {
        let a = i as f32 / 24.0 * TAU;
        rim.push(c + vec2(a.cos() * r * TW * 0.5 * v.s, a.sin() * r * TH * 0.5 * v.s));
    }
    polyline(p, &rim, Stroke::new(1.2 * v.s, shade(tint, 0.74)));
}

fn leaf_shape(
    p: &egui::Painter,
    center: Pos2,
    angle: f32,
    len: f32,
    wid: f32,
    color: Color32,
    s: f32,
) {
    let dir = vec2(angle.cos(), angle.sin());
    let perp = vec2(-dir.y, dir.x);
    let a = center - dir * len * 0.14;
    let b = center + dir * len * 0.45 + perp * wid * 0.5;
    let c = center + dir * len;
    let d = center + dir * len * 0.45 - perp * wid * 0.5;
    p.add(egui::epaint::Shape::convex_polygon(vec![a, b, c, d], color, Stroke::NONE));
    p.line_segment([a, c], Stroke::new(0.7 * s, shade_c(color, 0.76)));
}

fn draw_plant(p: &egui::Painter, v: &View, x: f32, y: f32, scale: f32, tint: [u8; 3]) {
    let s = v.s;
    let r = 0.4 * scale;
    shadow(p, v, x, y, r * 1.5, r * 1.5);
    box3(p, v, x, y, 0.0, r, r, 9.0 * scale, [148, 94, 70]);
    box3(p, v, x - 0.03, y - 0.03, 9.0 * scale, r + 0.06, r + 0.06, 2.0 * scale, [172, 112, 84]);
    let base = iso(v, x + r * 0.5, y + r * 0.5, 10.0 * scale);
    ellipse(p, base, r * TW * 0.3 * s, r * TH * 0.3 * s, col([64, 46, 36]));
    let n = 7;
    for i in 0..n {
        let j = i as f32 - (n - 1) as f32 * 0.5;
        let ang = -std::f32::consts::FRAC_PI_2 + j * 0.36 + (hash2(i, (x * 7.0) as i32) - 0.5) * 0.2;
        let len = (16.0 + hash2(i * 3, (y * 7.0) as i32) * 12.0) * scale * s;
        let tip = base + vec2(ang.cos() * len, ang.sin() * len * 0.78 - 8.0 * scale * s);
        p.line_segment([base, tip], Stroke::new(1.3 * scale * s, shade(tint, 0.5)));
        leaf_shape(p, tip, ang, len * 0.6, 6.4 * scale * s, shade(tint, 0.86 + hash2(i, 5) * 0.24), s);
    }
}

fn draw_floor_lamp(p: &egui::Painter, v: &View, x: f32, y: f32) {
    let s = v.s;
    let base = iso(v, x, y, 0.0);
    ellipse(p, base, 42.0 * s, 19.0 * s, rgba(255, 208, 140, 14));
    ellipse(p, base, 7.0 * s, 3.2 * s, col([66, 62, 58]));
    p.line_segment([base, iso(v, x, y, 60.0)], Stroke::new(1.8 * s, col([76, 72, 66])));
    let top = iso(v, x, y, 60.0);
    quad(
        p,
        [
            top + vec2(-5.0 * s, 0.0),
            top + vec2(5.0 * s, 0.0),
            top + vec2(9.5 * s, 12.0 * s),
            top + vec2(-9.5 * s, 12.0 * s),
        ],
        shade([242, 210, 152], 1.0),
    );
    polyline(
        p,
        &[top + vec2(-9.5 * s, 12.0 * s), top + vec2(9.5 * s, 12.0 * s)],
        Stroke::new(1.2 * s, shade([210, 176, 118], 0.9)),
    );
    ellipse(p, top + vec2(0.0, 11.0 * s), 18.0 * s, 9.0 * s, rgba(255, 210, 140, 22));
    p.circle_filled(top + vec2(0.0, 10.6 * s), 2.2 * s, col([255, 246, 214]));
}

fn draw_lounge(p: &egui::Painter, v: &View) {
    let v = &v.off(4.6, 3.9);
    draw_couch(p, v, 4.9, 8.75);
    draw_round_table(p, v, 6.35, 10.55, 0.85, 12.0, [164, 124, 90]);
    box3(p, v, 6.05, 10.3, 12.0, 0.44, 0.32, 1.7, [92, 128, 150]);
    box3(p, v, 6.08, 10.33, 13.7, 0.4, 0.3, 1.5, [206, 156, 106]);
    let mug = iso(v, 6.65, 10.4, 12.0);
    ellipse(p, mug, 2.6 * v.s, 1.5 * v.s, col([240, 238, 230]));
    p.line_segment([mug, mug + vec2(0.0, -3.2 * v.s)], Stroke::new(2.4 * v.s, col([236, 234, 226])));
    let vase = iso(v, 6.5, 10.85, 12.0);
    p.line_segment([vase, vase + vec2(0.0, -5.0 * v.s)], Stroke::new(4.0 * v.s, col([176, 194, 206])));
    for k in 0..4 {
        let a = -std::f32::consts::FRAC_PI_2 + (k as f32 - 1.5) * 0.5;
        let tip = vase + vec2(a.cos() * 6.0 * v.s, -8.0 * v.s + a.sin() * 5.0 * v.s);
        p.line_segment([vase + vec2(0.0, -4.0 * v.s), tip], Stroke::new(0.9 * v.s, col([96, 150, 100])));
        p.circle_filled(tip, 2.1 * v.s, col([236, 178, 190]));
    }
    draw_floor_lamp(p, v, 8.15, 8.55);
}

fn draw_light_patches(p: &egui::Painter, v: &View) {
    quad(
        p,
        [
            iso(v, 1.0, 0.5, 0.09),
            iso(v, 6.4, 0.5, 0.09),
            iso(v, 5.0, 4.8, 0.09),
            iso(v, -0.4, 4.8, 0.09),
        ],
        rgba(255, 214, 150, 15),
    );
    quad(
        p,
        [
            iso(v, 1.7, 0.7, 0.1),
            iso(v, 5.8, 0.7, 0.1),
            iso(v, 4.6, 4.2, 0.1),
            iso(v, 0.5, 4.2, 0.1),
        ],
        rgba(255, 224, 172, 11),
    );
    quad(
        p,
        [
            iso(v, 0.3, 11.0, 0.09),
            iso(v, 0.3, 14.2, 0.09),
            iso(v, 4.0, 15.0, 0.09),
            iso(v, 4.0, 11.8, 0.09),
        ],
        rgba(214, 236, 255, 12),
    );
    ellipse(p, iso(v, 6.5, 4.0, 0.1), 170.0 * v.s, 72.0 * v.s, rgba(255, 214, 150, 12));
    ellipse(p, iso(v, 10.5, 13.0, 0.1), 130.0 * v.s, 56.0 * v.s, rgba(255, 200, 140, 10));
}

fn draw_desk_plant(p: &egui::Painter, v: &View, x: f32, y: f32, z: f32) {
    let s = v.s;
    let c = iso(v, x, y, z);
    quad(
        p,
        [
            c + vec2(-3.2 * s, 0.0),
            c + vec2(3.2 * s, 0.0),
            c + vec2(2.5 * s, 5.2 * s),
            c + vec2(-2.5 * s, 5.2 * s),
        ],
        col([160, 104, 78]),
    );
    p.line_segment([c, c + vec2(0.0, -6.0 * s)], Stroke::new(1.0 * s, col([84, 132, 92])));
    for k in 0..4 {
        let a = -std::f32::consts::FRAC_PI_2 + (k as f32 - 1.5) * 0.45;
        let tip = c + vec2(a.cos() * 7.0 * s, -6.0 * s + a.sin() * 5.0 * s);
        leaf_shape(p, tip, a, 6.0 * s, 3.4 * s, col([96, 162, 108]), s);
    }
}

fn draw_desk_lamp(p: &egui::Painter, v: &View, x: f32, y: f32, z: f32) {
    let s = v.s;
    let base = iso(v, x, y, z);
    ellipse(p, base, 4.2 * s, 2.0 * s, col([62, 62, 70]));
    p.line_segment([base, base + vec2(0.0, -14.0 * s)], Stroke::new(1.4 * s, col([92, 94, 104])));
    let top = base + vec2(0.0, -14.0 * s);
    quad(
        p,
        [
            top + vec2(-3.0 * s, 0.0),
            top + vec2(3.0 * s, 0.0),
            top + vec2(6.0 * s, 5.0 * s),
            top + vec2(-6.0 * s, 5.0 * s),
        ],
        col([242, 208, 148]),
    );
    ellipse(p, top + vec2(0.0, 6.0 * s), 12.0 * s, 6.0 * s, rgba(255, 210, 140, 26));
}

fn draw_monitor(p: &egui::Painter, v: &View, h: &Human, t: f32) {
    let s = v.s;
    let (x, y) = h.desk;
    let mx = x + 0.26;
    let my = y + 0.2;
    let on = !matches!(h.state, WorkState::Idle | WorkState::Napping);
    box3(p, v, mx + 0.3, my + 0.02, 24.2, 0.32, 0.2, 1.5, [56, 60, 74]);
    box3(p, v, mx + 0.42, my + 0.06, 25.4, 0.08, 0.08, 5.4, [64, 68, 82]);
    box3(p, v, mx, my, 30.4, 0.92, 0.16, 13.0, [38, 40, 52]);
    let sq = [
        iso(v, mx + 0.05, my + 0.165, 31.5),
        iso(v, mx + 0.87, my + 0.165, 31.5),
        iso(v, mx + 0.87, my + 0.165, 42.5),
        iso(v, mx + 0.05, my + 0.165, 42.5),
    ];
    let base_scr = if on {
        mix(col([20, 26, 38]), col(h.color), 0.30)
    } else {
        col([24, 28, 40])
    };
    quad(p, sq, base_scr);
    quad(
        p,
        [
            bilerp(&sq, 0.0, 0.87),
            bilerp(&sq, 1.0, 0.87),
            bilerp(&sq, 1.0, 1.0),
            bilerp(&sq, 0.0, 1.0),
        ],
        rgba(0, 0, 0, 70),
    );
    for i in 0..3 {
        let c = [col([236, 118, 106]), col([240, 190, 100]), col([120, 208, 140])][i];
        p.circle_filled(bilerp(&sq, 0.07 + i as f32 * 0.06, 0.935), 0.85 * s, c);
    }
    if on {
        let lines = match h.id.as_str() {
            "tester" => 6,
            "docs" => 5,
            "reviewer" => 5,
            "analyst" => 4,
            _ => 7,
        };
        for i in 0..lines {
            let vv = 0.76 - i as f32 * 0.1;
            let w0 = 0.06 + hash2(i, 3) * 0.14;
            let w1 = 0.34 + hash2(i, 9) * 0.56;
            let c = if i % 4 == 0 {
                rgba(242, 190, 118, 200)
            } else {
                rgba(158, 222, 218, 175)
            };
            p.line_segment([bilerp(&sq, w0, vv), bilerp(&sq, w1, vv)], Stroke::new(1.1 * s, c));
        }
        let c = bilerp(&sq, 0.5, 0.5);
        ellipse(p, c, 13.0 * s, 7.0 * s, alpha(col(h.color), 34));
        ellipse(p, c + vec2(0.0, 14.0 * s), 20.0 * s, 6.0 * s, alpha(col(h.color), 20));
        if (t * 2.0).sin() > 0.5 {
            p.circle_filled(bilerp(&sq, 0.72, 0.18), 1.0 * s, rgba(255, 255, 255, 190));
        }
    } else {
        ellipse(p, bilerp(&sq, 0.5, 0.5), 9.0 * s, 4.5 * s, rgba(110, 130, 160, 36));
    }
    for i in 0..5 {
        let vv = 0.12 + i as f32 * 0.17;
        p.line_segment([bilerp(&sq, 0.0, vv), bilerp(&sq, 1.0, vv)], Stroke::new(0.55 * s, rgba(255, 255, 255, 13)));
    }
}

fn draw_desk(p: &egui::Painter, v: &View, h: &Human, t: f32) {
    let s = v.s;
    let (x, y) = h.desk;
    shadow(p, v, x, y, 1.9, 1.1);
    for (lx, ly) in [
        (x + 0.05, y + 0.05),
        (x + 1.77, y + 0.05),
        (x + 0.05, y + 0.96),
        (x + 1.77, y + 0.96),
    ] {
        box3(p, v, lx, ly, 0.0, 0.09, 0.09, 23.0, [92, 66, 46]);
    }
    box3(p, v, x, y, 22.8, 1.9, 1.1, 3.2, [162, 120, 84]);
    p.line_segment(
        [iso(v, x + 0.02, y, 26.05), iso(v, x + 1.88, y, 26.05)],
        Stroke::new(1.0 * s, rgba(255, 240, 210, 70)),
    );
    box3(p, v, x + 1.33, y + 0.05, 0.0, 0.53, 0.94, 21.0, [124, 90, 62]);
    for k in 0..2 {
        let z = 3.0 + k as f32 * 9.2;
        quad(
            p,
            [
                iso(v, x + 1.39, y + 0.995, z),
                iso(v, x + 1.8, y + 0.995, z),
                iso(v, x + 1.8, y + 0.995, z + 7.6),
                iso(v, x + 1.39, y + 0.995, z + 7.6),
            ],
            rgba(56, 40, 30, 160),
        );
        p.line_segment(
            [iso(v, x + 1.55, y + 1.0, z + 3.8), iso(v, x + 1.65, y + 1.0, z + 3.8)],
            Stroke::new(1.2 * s, rgba(222, 202, 172, 190)),
        );
    }
    draw_monitor(p, v, h, t);
    box3(p, v, x + 0.42, y + 0.64, 26.0, 0.64, 0.24, 0.9, [66, 70, 82]);
    for k in 0..4 {
        p.line_segment(
            [iso(v, x + 0.48, y + 0.67 + k as f32 * 0.05, 26.9), iso(v, x + 1.0, y + 0.67 + k as f32 * 0.05, 26.9)],
            Stroke::new(0.5 * s, rgba(255, 255, 255, 38)),
        );
    }
    ellipse(p, iso(v, x + 1.22, y + 0.72, 26.4), 2.0 * s, 1.1 * s, col([70, 74, 86]));
    let mug = iso(v, x + 1.66, y + 0.26, 26.0);
    ellipse(p, mug, 2.4 * s, 1.4 * s, col([238, 226, 208]));
    p.line_segment([mug, mug + vec2(0.0, -2.8 * s)], Stroke::new(2.4 * s, col([236, 224, 206])));
    if (t * 0.8).sin() > 0.2 {
        for k in 0..2 {
            let x0 = mug.x + (k as f32 - 0.5) * 2.0 * s;
            polyline(
                p,
                &[
                    Pos2::new(x0, mug.y - 5.0 * s),
                    Pos2::new(x0 + 1.2 * s, mug.y - 7.5 * s),
                    Pos2::new(x0 - 0.6 * s, mug.y - 10.0 * s),
                ],
                Stroke::new(0.8 * s, rgba(255, 255, 255, 60)),
            );
        }
    }
    let nb = iso(v, x + 1.52, y + 0.68, 26.0);
    p.rect_filled(
        Rect::from_center_size(nb + vec2(0.0, -1.0 * s), Vec2::new(10.0 * s, 6.5 * s)),
        CornerRadius::same(1),
        col([226, 198, 124]),
    );
    polyline(
        p,
        &[
            nb + vec2(-3.4 * s, -2.0 * s),
            nb + vec2(2.6 * s, -3.4 * s),
        ],
        Stroke::new(0.7 * s, rgba(150, 120, 70, 180)),
    );
    draw_desk_plant(p, v, x + 0.11, y + 0.9, 26.0);
    if h.is_manager {
        draw_desk_lamp(p, v, x + 1.62, y + 0.36, 26.0);
    }
    draw_chair(p, v, x + 1.42, y + 1.18);
}

fn state_col(st: WorkState) -> Color32 {
    match st {
        WorkState::Idle => col([138, 144, 164]),
        WorkState::Working => col([255, 196, 92]),
        WorkState::Thinking => col([116, 200, 255]),
        WorkState::Tool => col([116, 226, 190]),
        WorkState::Waiting => col([255, 152, 92]),
        WorkState::Done => col([132, 226, 140]),
        WorkState::Error => col([255, 106, 106]),
        WorkState::Napping => col([176, 154, 240]),
    }
}

fn draw_chair(p: &egui::Painter, v: &View, px: f32, py: f32) {
    let s = v.s;
    let base = iso(v, px, py, 0.0);
    let chair = col([56, 60, 76]);
    ellipse(p, base + vec2(0.0, 1.0 * s), 12.0 * s, 5.0 * s, rgba(12, 12, 20, 52));
    p.line_segment([base, base + vec2(0.0, -17.0 * s)], Stroke::new(1.8 * s, shade_c(chair, 0.7)));
    ellipse(p, base, 7.0 * s, 3.2 * s, alpha(shade_c(chair, 0.72), 220));
    ellipse(p, base + vec2(0.0, -30.0 * s), 9.6 * s, 9.2 * s, alpha(shade_c(chair, 0.92), 238));
    ellipse(p, base + vec2(0.0, -33.5 * s), 7.0 * s, 2.8 * s, alpha(shade_c(chair, 1.18), 170));
    polyline(
        p,
        &[
            base + vec2(-8.6 * s, -31.6 * s),
            base + vec2(0.0, -37.4 * s),
            base + vec2(8.6 * s, -31.6 * s),
        ],
        Stroke::new(1.0 * s, rgba(158, 170, 202, 44)),
    );
}

fn draw_head(p: &egui::Painter, v: &View, h: &Human, head: Pos2, seed: f32) {
    let s = v.s;
    let skin = [232, 192, 160];
    p.circle_filled(head + vec2(-6.1 * s, 1.0 * s), 2.2 * s, col(skin));
    p.circle_filled(head + vec2(6.1 * s, 1.0 * s), 2.2 * s, col(skin));
    p.circle_filled(head + vec2(0.0, 1.4 * s), 7.2 * s, shade(h.hair, 0.9));
    p.circle_filled(head + vec2(0.0, -0.6 * s), 6.9 * s, col(h.hair));
    ellipse(
        p,
        head + vec2(-2.0 * s, -2.8 * s),
        4.2 * s,
        2.8 * s,
        alpha(shade(h.hair, 1.5), 62),
    );
    match (seed as u32) % 4 {
        0 => {
            p.circle_filled(head + vec2(0.0, -7.2 * s), 3.4 * s, col(h.hair));
            p.circle_filled(head + vec2(-0.9 * s, -8.0 * s), 1.4 * s, alpha(shade(h.hair, 1.6), 70));
        }
        1 => {
            ellipse(p, head + vec2(6.2 * s, 2.6 * s), 2.8 * s, 5.0 * s, shade(h.hair, 0.94));
            p.circle_filled(head + vec2(6.6 * s, 6.0 * s), 1.8 * s, alpha(shade(h.hair, 0.8), 220));
        }
        2 => {
            ellipse(p, head + vec2(-6.4 * s, 1.4 * s), 2.4 * s, 4.8 * s, shade(h.hair, 0.94));
            ellipse(p, head + vec2(6.4 * s, 1.4 * s), 2.4 * s, 4.8 * s, shade(h.hair, 0.9));
        }
        _ => {}
    }
    if h.id == "coder" || h.id == "analyst" {
        polyline(
            p,
            &[
                head + vec2(-6.7 * s, -0.6 * s),
                head + vec2(-3.6 * s, -8.2 * s),
                head + vec2(3.6 * s, -8.2 * s),
                head + vec2(6.7 * s, -0.6 * s),
            ],
            Stroke::new(1.7 * s, col([46, 48, 60])),
        );
        ellipse(p, head + vec2(-6.6 * s, -0.2 * s), 2.2 * s, 3.2 * s, col([40, 42, 54]));
        ellipse(p, head + vec2(6.6 * s, -0.2 * s), 2.2 * s, 3.2 * s, col([40, 42, 54]));
    }
}

fn draw_state_badge(p: &egui::Painter, v: &View, h: &Human, t: f32, head: Pos2, seed: f32) {
    let s = v.s;
    let top = head + vec2(0.0, -14.5 * s);
    match h.state {
        WorkState::Idle => {
            p.circle_filled(top, 1.6 * s, rgba(150, 156, 176, 120));
        }
        WorkState::Napping => {
            for k in 0..3 {
                let ph = (t * 0.55 + k as f32 * 0.34 + seed * 0.01) % 1.0;
                let pos = head + vec2(6.0 * s + ph * 8.0 * s, -9.0 * s - ph * 17.0 * s);
                p.text(
                    pos,
                    Align2::CENTER_CENTER,
                    "z",
                    FontId::proportional(7.0 * s.max(0.9) + ph * 2.5),
                    rgba(226, 222, 248, ((1.0 - ph) * 175.0) as u8),
                );
            }
        }
        WorkState::Error => {
            p.circle_filled(top, 6.0 * s, rgba(255, 96, 96, 45));
            p.text(top, Align2::CENTER_CENTER, "!", FontId::proportional(10.0 * s.max(0.9)), col([255, 120, 120]));
        }
        WorkState::Done => {
            p.circle_filled(top, 6.0 * s, rgba(120, 226, 140, 40));
            p.text(top, Align2::CENTER_CENTER, "\u{2713}", FontId::proportional(9.0 * s.max(0.9)), col([140, 232, 150]));
        }
        st => {
            let pulse = 1.0 + (t * 3.4 + seed).sin() * 0.22;
            p.circle_filled(top, 4.8 * s * pulse, alpha(state_col(st), 48));
            p.circle_filled(top, 2.5 * s, state_col(st));
            p.circle_filled(top, 1.2 * s, rgba(255, 255, 255, 220));
        }
    }
}

fn draw_person(p: &egui::Painter, v: &View, h: &Human, t: f32) {
    let s = v.s;
    let seed = (h.id.bytes().fold(0u32, |a, b| a + b as u32) % 97) as f32;
    let base = iso(v, h.pos.0, h.pos.1, 0.0);
    if !h.seated {
        draw_person_standing(p, v, h, t, base, seed);
        return;
    }
    let active = matches!(h.state, WorkState::Working | WorkState::Thinking | WorkState::Tool);
    let bob = if active {
        (t * 6.0 + seed).sin() * 1.5 * s
    } else {
        (t * 1.2 + seed).sin() * 0.5 * s
    };
    let skin = [232, 192, 160];
    let shirt = h.color;

    if active {
        ellipse(p, base + vec2(0.0, -26.0 * s), 17.0 * s, 13.0 * s, alpha(col(shirt), 14));
    }
    ellipse(p, base + vec2(0.0, 1.5 * s), 12.0 * s, 5.0 * s, rgba(12, 12, 20, 52));

    p.rect_filled(
        Rect::from_center_size(
            base + vec2(0.0, -36.0 * s + bob),
            Vec2::new(4.2 * s, 5.2 * s),
        ),
        CornerRadius::same(2),
        col(skin),
    );

    let tc = base + vec2(0.0, -28.0 * s + bob);
    ellipse(p, tc, 7.5 * s, 8.6 * s, col(shirt));
    ellipse(p, tc + vec2(-2.0 * s, -1.6 * s), 5.4 * s, 6.4 * s, shade(shirt, 1.10));
    ellipse(p, tc + vec2(3.0 * s, 2.6 * s), 4.6 * s, 5.6 * s, alpha(shade(shirt, 0.74), 140));
    p.line_segment(
        [tc + vec2(-5.6 * s, -3.4 * s), tc + vec2(5.6 * s, -3.4 * s)],
        Stroke::new(1.1 * s, rgba(255, 255, 255, 32)),
    );
    let rim = if active {
        rgba(255, 242, 216, 78)
    } else {
        rgba(255, 242, 216, 34)
    };
    polyline(
        p,
        &[
            tc + vec2(-7.1 * s, 6.4 * s),
            tc + vec2(-6.5 * s, -4.4 * s),
            tc + vec2(-0.8 * s, -8.4 * s),
        ],
        Stroke::new(1.3 * s, rim),
    );
    if h.is_manager {
        polyline(
            p,
            &[tc + vec2(-3.0 * s, -6.0 * s), tc + vec2(0.0, 2.0 * s), tc + vec2(3.0 * s, -6.0 * s)],
            Stroke::new(1.0 * s, alpha(col([244, 232, 208]), 120)),
        );
    }

    for side in [-1.0f32, 1.0] {
        let tap = if active {
            ((t * 9.0 + side * 2.0 + seed).sin()) * 0.9 * s
        } else {
            0.0
        };
        let sh = tc + vec2(side * 6.2 * s, -1.6 * s);
        let hand = base + vec2(side * 6.4 * s, -23.0 * s + tap);
        polyline(
            p,
            &[sh, sh + vec2(side * 2.4 * s, 4.6 * s), hand],
            Stroke::new(3.4 * s, shade(shirt, 0.87)),
        );
        p.circle_filled(hand, 1.7 * s, col(skin));
    }

    let head = base + vec2(0.0, -43.0 * s + bob);
    draw_head(p, v, h, head, seed);
    draw_state_badge(p, v, h, t, head, seed);
}

fn draw_person_standing(p: &egui::Painter, v: &View, h: &Human, t: f32, base: Pos2, seed: f32) {
    let s = v.s;
    let shirt = h.color;
    let skin = [232, 192, 160];
    let pants = shade(shirt, 0.46);
    let moving = !h.path.is_empty();
    let ph = t * 8.5 + seed * 0.7;
    let swing = if moving { ph.sin() * 4.2 * s } else { 0.0 };
    let bob = if moving {
        (ph * 2.0).sin().abs() * 1.5 * s
    } else {
        (t * 1.3 + seed).sin() * 0.55 * s
    };
    let crouch = if h.petting > 0.0 { 4.0 * s } else { 0.0 };

    ellipse(p, base + vec2(0.0, 1.2 * s), 12.0 * s, 5.0 * s, rgba(12, 12, 20, 62));
    ellipse(p, base + vec2(3.0 * s, 0.8 * s), 6.0 * s, 2.4 * s, rgba(12, 12, 20, 40));

    let hip = base + vec2(0.0, -25.0 * s + bob + crouch);
    for (side, sw) in [(-1.0f32, swing), (1.0, -swing)] {
        let knee = base + vec2(side * 2.6 * s + sw * 0.35, -13.0 * s + bob * 0.5 + crouch * 0.5);
        let foot = base + vec2(side * 3.2 * s + sw, -1.0 * s);
        polyline(p, &[hip + vec2(side * 2.6 * s, 0.0), knee, foot], Stroke::new(4.1 * s, pants));
        ellipse(p, foot + vec2(side * 1.2 * s, 0.2 * s), 3.4 * s, 1.7 * s, shade_c(pants, 0.55));
    }

    let tc = base + vec2(0.0, -37.0 * s + bob + crouch);
    ellipse(p, tc, 7.8 * s, 10.2 * s, col(shirt));
    ellipse(p, tc + vec2(-2.2 * s, -2.0 * s), 5.6 * s, 8.0 * s, shade(shirt, 1.1));
    ellipse(p, tc + vec2(2.8 * s, 2.4 * s), 5.0 * s, 7.2 * s, alpha(shade(shirt, 0.76), 150));
    p.line_segment(
        [tc + vec2(-5.8 * s, -4.4 * s), tc + vec2(5.8 * s, -4.4 * s)],
        Stroke::new(1.0 * s, rgba(255, 255, 255, 34)),
    );
    polyline(
        p,
        &[
            tc + vec2(-7.2 * s, 7.4 * s),
            tc + vec2(-6.6 * s, -5.0 * s),
            tc + vec2(-0.6 * s, -9.4 * s),
        ],
        Stroke::new(1.3 * s, rgba(255, 242, 216, 60)),
    );
    if h.is_manager {
        polyline(
            p,
            &[tc + vec2(-3.0 * s, -7.0 * s), tc + vec2(0.0, 1.0 * s), tc + vec2(3.0 * s, -7.0 * s)],
            Stroke::new(1.0 * s, alpha(col([244, 232, 208]), 120)),
        );
    }

    let exercising = h.spot == Spot::Gym && !moving;
    for side in [-1.0f32, 1.0] {
        let sh = tc + vec2(side * 6.4 * s, -2.2 * s);
        let (elbow, hand) = if h.petting > 0.0 && side > 0.0 {
            (
                sh + vec2(2.6 * s, 4.6 * s),
                base + vec2(10.5 * s, -22.0 * s),
            )
        } else if exercising {
            let lift = (t * 3.6 + seed).sin().abs() * 10.0 * s;
            (
                sh + vec2(side * 3.2 * s, -2.0 * s),
                sh + vec2(side * 5.0 * s, -8.0 * s - lift),
            )
        } else {
            let arm_swing = if moving { swing * 0.5 } else { 0.0 };
            (
                sh + vec2(side * 2.6 * s, 5.0 * s),
                base + vec2(side * 5.4 * s, -23.0 * s - arm_swing),
            )
        };
        polyline(p, &[sh, elbow, hand], Stroke::new(3.2 * s, shade(shirt, 0.86)));
        p.circle_filled(hand, 1.7 * s, col(skin));
        if h.spot == Spot::Pantry && side < 0.0 && !moving {
            let mug = hand + vec2(0.0, -1.0 * s);
            p.rect_filled(
                Rect::from_center_size(mug, Vec2::new(5.0 * s, 4.6 * s)),
                CornerRadius::same(1),
                col([238, 228, 210]),
            );
            p.line_segment(
                [mug + vec2(2.0 * s, -1.6 * s), mug + vec2(3.4 * s, -1.6 * s)],
                Stroke::new(1.0 * s, col([238, 228, 210])),
            );
        }
    }

    let head = base + vec2(0.0, -53.0 * s + bob + crouch);
    p.rect_filled(
        Rect::from_center_size(head + vec2(0.0, 6.4 * s), Vec2::new(4.0 * s, 5.0 * s)),
        CornerRadius::same(2),
        col(skin),
    );
    draw_head(p, v, h, head, seed);

    if h.petting > 0.0 {
        let hc = rgba(242, 146, 164, 210);
        for k in 0..2 {
            let hp = base + vec2(10.0 * s + k as f32 * 5.0 * s, -26.0 * s - (k as f32) * 4.0 * s - (t * 1.6 + k as f32).sin() * 2.0 * s);
            p.circle_filled(hp + vec2(-1.5 * s, -1.0 * s), 1.8 * s, hc);
            p.circle_filled(hp + vec2(1.5 * s, -1.0 * s), 1.8 * s, hc);
            p.add(egui::epaint::Shape::convex_polygon(
                vec![hp + vec2(-3.2 * s, -0.5 * s), hp + vec2(3.2 * s, -0.5 * s), hp + vec2(0.0, 3.2 * s)],
                hc,
                Stroke::NONE,
            ));
        }
    }

    draw_state_badge(p, v, h, t, head, seed);
}

fn draw_cat(p: &egui::Painter, v: &View, cat: &OfficeCat, t: f32, owner: Option<&Human>) {
    let s = v.s * 0.9;
    let c = iso(v, cat.pos.0, cat.pos.1, 0.0);
    let fur = col(cat.color);
    let light = shade(cat.color, 1.2);
    let dark = shade(cat.color, 0.74);
    let ph = cat.phase;
    let moving = (cat.pos.0 - cat.target.0).abs() > 0.03 || (cat.pos.1 - cat.target.1).abs() > 0.03;
    let bob = if moving {
        (t * 9.0 + ph).sin().abs() * 1.7 * s
    } else {
        (t * 1.5 + ph).sin() * 0.5 * s
    };
    ellipse(p, c + vec2(0.0, 2.0 * s), 11.0 * s, 4.5 * s, rgba(12, 12, 20, 62));

    if cat.mood == CatMood::Sleepy {
        let curl = [
            c + vec2(-8.0 * s, -1.0 * s),
            c + vec2(-11.0 * s, -4.0 * s),
            c + vec2(-8.0 * s, -7.0 * s),
        ];
        polyline(p, &curl, Stroke::new(2.6 * s, dark));
        ellipse(p, c + vec2(-1.0 * s, -4.0 * s), 9.5 * s, 5.2 * s, fur);
        ellipse(p, c + vec2(-2.5 * s, -5.4 * s), 6.0 * s, 3.2 * s, alpha(light, 150));
        let head = c + vec2(6.0 * s, -4.0 * s);
        p.circle_filled(head, 5.6 * s, light);
        for dx in [-3.6f32, 3.6] {
            let hx = head.x + dx * s;
            p.add(egui::epaint::Shape::convex_polygon(
                vec![
                    Pos2::new(hx - 2.2 * s, head.y - 2.6 * s),
                    Pos2::new(hx + 0.4 * s, head.y - 7.2 * s),
                    Pos2::new(hx + 2.6 * s, head.y - 2.0 * s),
                ],
                light,
                Stroke::NONE,
            ));
        }
        p.line_segment(
            [head + vec2(-2.6 * s, -0.4 * s), head + vec2(-0.6 * s, 0.2 * s)],
            Stroke::new(1.0 * s, col([70, 52, 48])),
        );
        p.line_segment(
            [head + vec2(1.0 * s, 0.2 * s), head + vec2(3.0 * s, -0.4 * s)],
            Stroke::new(1.0 * s, col([70, 52, 48])),
        );
        for k in 0..2 {
            let pp = (t * 0.5 + k as f32 * 0.5 + ph) % 1.0;
            p.text(
                head + vec2(4.0 * s + pp * 6.0 * s, -8.0 * s - pp * 12.0 * s),
                Align2::CENTER_CENTER,
                "z",
                FontId::proportional(6.0 * s.max(0.85) + pp * 2.0),
                rgba(226, 222, 248, ((1.0 - pp) * 160.0) as u8),
            );
        }
        return;
    }

    let wig = (t * 1.9 + ph).sin() * 2.2 * s;
    let tail = [
        c + vec2(-5.0 * s, -2.0 * s - bob),
        c + vec2(-10.0 * s, 1.0 * s + wig * 0.4),
        c + vec2(-12.5 * s, -4.0 * s + wig),
        c + vec2(-9.5 * s, -8.0 * s + wig * 1.5),
    ];
    polyline(p, &tail, Stroke::new(2.9 * s, fur));
    p.circle_filled(tail[3], 1.35 * s, light);

    let body = c + vec2(0.0, -7.0 * s - bob);
    ellipse(p, body, 8.6 * s, 6.5 * s, fur);
    ellipse(p, body + vec2(3.4 * s, 1.0 * s), 4.9 * s, 5.3 * s, light);
    if (cat.color[0] as u32 + cat.color[1] as u32) % 3 == 0 {
        for k in 0..3 {
            p.line_segment(
                [
                    body + vec2(-6.0 * s + k as f32 * 4.2 * s, -3.6 * s),
                    body + vec2(-4.6 * s + k as f32 * 4.2 * s, -0.6 * s),
                ],
                Stroke::new(1.0 * s, alpha(dark, 170)),
            );
        }
    }
    let leg_swing = if moving { (t * 10.0 + ph).sin() * 1.6 * s } else { 0.0 };
    for (lx, sw) in [(4.4f32, leg_swing), (-2.4f32, -leg_swing)] {
        p.line_segment(
            [
                c + vec2(lx * s, -6.0 * s),
                c + vec2(lx * s + sw, -1.0 * s),
            ],
            Stroke::new(2.3 * s, fur),
        );
        p.circle_filled(c + vec2(lx * s + sw, -0.6 * s), 1.5 * s, light);
    }

    let tilt = if cat.mood == CatMood::Curious { 1.6 * s } else { 0.0 };
    let head = c + vec2(4.6 * s + tilt, -14.0 * s - bob);
    for dx in [-4.2f32, 4.2] {
        let hx = head.x + dx * s;
        p.add(egui::epaint::Shape::convex_polygon(
            vec![
                Pos2::new(hx - 2.4 * s, head.y - 3.0 * s),
                Pos2::new(hx + 0.6 * s, head.y - 8.6 * s),
                Pos2::new(hx + 3.0 * s, head.y - 2.4 * s),
            ],
            light,
            Stroke::NONE,
        ));
        p.add(egui::epaint::Shape::convex_polygon(
            vec![
                Pos2::new(hx - 1.1 * s, head.y - 3.4 * s),
                Pos2::new(hx + 0.6 * s, head.y - 6.6 * s),
                Pos2::new(hx + 1.6 * s, head.y - 3.0 * s),
            ],
            rgba(232, 164, 164, 190),
            Stroke::NONE,
        ));
    }
    p.circle_filled(head, 6.1 * s, light);
    ellipse(p, head + vec2(-1.6 * s, -1.6 * s), 3.6 * s, 2.4 * s, alpha(shade(cat.color, 1.45), 80));

    let squint = cat.mood == CatMood::Happy || cat.mood == CatMood::Excited;
    let blink = (t * 0.9 + ph).sin() > 0.965;
    for (ex, flip) in [(-2.4f32, 1.0f32), (3.0, -1.0)] {
        let ep = head + vec2(ex * s, 0.0);
        if squint || blink {
            polyline(
                p,
                &[ep + vec2(-1.6 * s, 0.4 * s), ep + vec2(1.6 * s, -0.4 * s * flip)],
                Stroke::new(1.1 * s, col([54, 44, 46])),
            );
        } else {
            ellipse(p, ep, 1.55 * s, 1.9 * s, col([46, 40, 44]));
            p.circle_filled(ep + vec2(0.5 * s, -0.6 * s), 0.55 * s, rgba(255, 255, 255, 220));
        }
    }
    let nose = head + vec2(0.4 * s, 2.6 * s);
    p.add(egui::epaint::Shape::convex_polygon(
        vec![
            nose + vec2(-1.1 * s, 0.0),
            nose + vec2(1.1 * s, 0.0),
            nose + vec2(0.0, 1.3 * s),
        ],
        col([224, 148, 152]),
        Stroke::NONE,
    ));
    p.line_segment(
        [nose + vec2(0.0, 1.2 * s), nose + vec2(0.0, 2.4 * s)],
        Stroke::new(0.8 * s, col([96, 76, 72])),
    );
    for k in 0..2 {
        let yy = 2.0 * s + k as f32 * 1.4 * s;
        p.line_segment(
            [head + vec2(-3.0 * s, yy), head + vec2(-9.0 * s, yy - 0.8 * s)],
            Stroke::new(0.6 * s, rgba(255, 255, 255, 110)),
        );
        p.line_segment(
            [head + vec2(3.6 * s, yy), head + vec2(9.6 * s, yy - 0.8 * s)],
            Stroke::new(0.6 * s, rgba(255, 255, 255, 110)),
        );
    }

    let collar_c = owner.map(|h| col(h.color)).unwrap_or(col([60, 64, 78]));
    ellipse(p, head + vec2(0.0, 4.6 * s), 4.8 * s, 1.5 * s, collar_c);
    p.circle_filled(head + vec2(0.6 * s, 6.2 * s), 1.2 * s, col([240, 202, 118]));

    if cat.mood == CatMood::Happy || cat.mood == CatMood::Excited {
        let hp = head + vec2(0.0, -10.0 * s + (t * 2.0 + ph).sin() * 1.2 * s);
        let hc = rgba(242, 146, 164, 205);
        p.circle_filled(hp + vec2(-1.5 * s, -1.0 * s), 1.9 * s, hc);
        p.circle_filled(hp + vec2(1.5 * s, -1.0 * s), 1.9 * s, hc);
        p.add(egui::epaint::Shape::convex_polygon(
            vec![hp + vec2(-3.2 * s, -0.5 * s), hp + vec2(3.2 * s, -0.5 * s), hp + vec2(0.0, 3.3 * s)],
            hc,
            Stroke::NONE,
        ));
    }
}

fn wrap_text(text: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cut = false;
    for word in text.split_whitespace() {
        if out.len() >= 2 {
            cut = true;
            break;
        }
        if cur.is_empty() {
            cur.push_str(word);
        } else if cur.chars().count() + 1 + word.chars().count() <= max {
            cur.push(' ');
            cur.push_str(word);
        } else {
            out.push(cur.clone());
            cur.clear();
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        if out.len() < 2 {
            out.push(cur);
        } else {
            cut = true;
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    if cut {
        if let Some(last) = out.last_mut() {
            let mut s: String = last.chars().take(max.saturating_sub(1)).collect();
            s.push('\u{2026}');
            *last = s;
        }
    }
    for l in out.iter_mut() {
        if l.chars().count() > max {
            let mut s: String = l.chars().take(max.saturating_sub(1)).collect();
            s.push('\u{2026}');
            *l = s;
        }
    }
    out
}

fn bubble(p: &egui::Painter, anchor: Pos2, text: &str, accent: Color32) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let lines = wrap_text(text, 26);
    let w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * 5.6 + 22.0;
    let h = 9.0 + lines.len() as f32 * 13.0;
    let rect = Rect::from_min_size(Pos2::new(anchor.x - w * 0.5, anchor.y - h - 11.0), Vec2::new(w, h));
    p.rect_filled(rect.translate(vec2(1.5, 2.5)), CornerRadius::same(7), rgba(8, 10, 18, 55));
    p.rect_filled(rect, CornerRadius::same(7), col([252, 249, 240]));
    p.add(egui::epaint::Shape::convex_polygon(
        vec![
            Pos2::new(anchor.x - 6.0, rect.bottom() - 1.5),
            Pos2::new(anchor.x + 6.0, rect.bottom() - 1.5),
            Pos2::new(anchor.x, anchor.y),
        ],
        col([252, 249, 240]),
        Stroke::NONE,
    ));
    p.rect_filled(
        Rect::from_min_size(rect.min + vec2(0.0, 5.0), Vec2::new(3.0, h - 10.0)),
        CornerRadius::same(2),
        accent,
    );
    for (i, line) in lines.iter().enumerate() {
        p.text(
            Pos2::new(rect.left() + 10.0, rect.top() + 3.5 + i as f32 * 13.0),
            Align2::LEFT_TOP,
            line,
            FontId::proportional(10.0),
            col([54, 50, 64]),
        );
    }
}

fn name_chip(p: &egui::Painter, anchor: Pos2, name: &str, accent: Color32, st: WorkState) {
    let w = name.chars().count() as f32 * 6.1 + 31.0;
    let rect = Rect::from_center_size(anchor, Vec2::new(w, 17.0));
    p.rect_filled(rect.translate(vec2(1.0, 2.0)), CornerRadius::same(5), rgba(6, 8, 16, 55));
    p.rect_filled(rect, CornerRadius::same(5), rgba(24, 27, 40, 234));
    p.rect_filled(
        Rect::from_min_size(rect.min + vec2(4.0, 4.0), Vec2::new(3.0, 9.0)),
        CornerRadius::same(2),
        accent,
    );
    p.text(
        Pos2::new(rect.left() + 11.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(10.0),
        rgba(246, 243, 236, 242),
    );
    p.circle_filled(rect.right_center() - vec2(8.0, 0.0), 3.0, state_col(st));
    if st != WorkState::Idle {
        p.circle_filled(rect.right_center() - vec2(8.0, 0.0), 1.25, rgba(255, 255, 255, 210));
    }
}

fn cat_name(p: &egui::Painter, anchor: Pos2, name: &str, accent: Color32) {
    let w = name.chars().count() as f32 * 5.2 + 10.0;
    let r = Rect::from_center_size(anchor, Vec2::new(w, 11.0));
    p.rect_filled(r, CornerRadius::same(4), rgba(18, 20, 32, 110));
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(8.0),
        alpha(shade_c(accent, 1.22), 215),
    );
}

fn draw_bg(p: &egui::Painter, rect: Rect) {
    let steps = 22;
    let top = col([30, 34, 56]);
    let bot = col([12, 14, 24]);
    for i in 0..steps {
        let y0 = rect.top() + rect.height() * i as f32 / steps as f32;
        let y1 = rect.top() + rect.height() * (i + 1) as f32 / steps as f32 + 1.0;
        p.rect_filled(
            Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1)),
            CornerRadius::ZERO,
            mix(top, bot, i as f32 / (steps - 1) as f32),
        );
    }
    ellipse(p, rect.center() + vec2(0.0, 34.0), rect.width() * 0.44, rect.height() * 0.34, rgba(96, 78, 62, 22));
    ellipse(p, rect.center() + vec2(0.0, 34.0), rect.width() * 0.27, rect.height() * 0.21, rgba(126, 100, 72, 16));
}

fn vignette(p: &egui::Painter, rect: Rect) {
    let steps = 9;
    let band = 8.0;
    for i in 0..steps {
        let a = ((steps - i) as f32 * 2.3) as u8;
        let inset = i as f32 * band;
        let r = Rect::from_min_max(rect.min + vec2(inset, inset), rect.max - vec2(inset, inset));
        if r.width() <= band * 2.0 || r.height() <= band * 2.0 {
            continue;
        }
        let c = rgba(6, 8, 16, a);
        p.rect_filled(Rect::from_min_max(r.min, Pos2::new(r.right(), r.top() + band)), CornerRadius::ZERO, c);
        p.rect_filled(Rect::from_min_max(Pos2::new(r.left(), r.bottom() - band), r.max), CornerRadius::ZERO, c);
        p.rect_filled(Rect::from_min_max(r.min, Pos2::new(r.left() + band, r.bottom())), CornerRadius::ZERO, c);
        p.rect_filled(Rect::from_min_max(Pos2::new(r.right() - band, r.top()), r.max), CornerRadius::ZERO, c);
    }
}

fn motes(p: &egui::Painter, rect: Rect, t: f32) {
    for i in 0..26 {
        let a = hash2(i, 11);
        let b = hash2(i, 29);
        let x = rect.left() + a * rect.width() + (t * 0.3 + i as f32).sin() * 12.0;
        let y = rect.top() + b * rect.height() + (t * 0.5 + i as f32 * 1.7).cos() * 9.0;
        let al = 18.0 + 30.0 * (t * 0.8 + a * 6.0).sin().abs();
        p.circle_filled(Pos2::new(x, y), 1.15, rgba(255, 226, 176, al as u8));
    }
}

pub fn draw(ui: &mut Ui, humans: &[Human], cats: &[OfficeCat], cam: &mut Camera, time: f64) {
    let available = ui.available_size();
    let (rect, resp) = ui.allocate_exact_size(available, Sense::drag());
    let p = ui.painter().clone().with_clip_rect(rect);
    let t = time as f32;

    cam.zoom = (cam.zoom * ui.input(|i| i.zoom_delta())).clamp(0.55, 2.5);
    if resp.dragged() {
        cam.pan += resp.drag_delta();
    }
    if resp.double_clicked() {
        cam.pan = Vec2::ZERO;
        cam.zoom = 1.0;
    }

    let s = (rect.width() / ((PLAN_W + PLAN_D) * 24.0 + 30.0))
        .min(rect.height() / ((PLAN_W + PLAN_D) * 12.0 + WALL_H + 30.0))
        * cam.zoom;
    let origin = rect.center() + cam.pan
        - vec2(
            (PLAN_W - PLAN_D) * 12.0 * s,
            ((PLAN_W + PLAN_D) * 12.0 - WALL_H) * 0.5 * s,
        );
    let view = View { origin, s, ox: 0.0, oy: 0.0 };

    draw_bg(&p, rect);
    draw_floor(&p, &view);
    draw_rug(&p, &view, 2.6, 1.9, 13.6, 8.0, [52, 90, 92], [208, 192, 158], false);
    draw_rug(&p, &view, 9.3, 12.2, 13.2, 15.2, [186, 160, 124], [226, 208, 172], true);
    let mgr = iso(&view, 5.75, 12.9, 0.5);
    ellipse(&p, mgr, 68.0 * s, 34.0 * s, rgba(50, 80, 82, 215));
    ellipse(&p, mgr, 61.0 * s, 30.0 * s, rgba(76, 112, 112, 235));
    let mut mgr_rim: Vec<Pos2> = Vec::with_capacity(42);
    for i in 0..=40 {
        let a = i as f32 / 40.0 * std::f32::consts::TAU;
        mgr_rim.push(mgr + vec2(a.cos() * 68.0 * s, a.sin() * 34.0 * s));
    }
    polyline(&p, &mgr_rim, Stroke::new(1.3 * s, rgba(34, 58, 60, 190)));
    let mut mgr_in: Vec<Pos2> = Vec::with_capacity(42);
    for i in 0..=40 {
        let a = i as f32 / 40.0 * std::f32::consts::TAU;
        mgr_in.push(mgr + vec2(a.cos() * 63.5 * s, a.sin() * 31.5 * s));
    }
    polyline(&p, &mgr_in, Stroke::new(0.8 * s, rgba(126, 166, 160, 70)));
    draw_light_patches(&p, &view);
    draw_wall_decor(&p, &view, t);
    draw_server(&p, &view, t);
    draw_bookshelf(&p, &view);
    draw_reception(&p, &view);
    draw_cooler(&p, &view);
    draw_credenza(&p, &view);
    draw_printer(&p, &view);
    draw_glass(&p, &view);
    draw_meeting(&p, &view, t);
    draw_lounge(&p, &view);
    draw_plant(&p, &view, 7.4, 0.6, 1.02, [84, 150, 104]);
    draw_plant(&p, &view, 20.6, 0.6, 0.95, [96, 162, 112]);
    draw_plant(&p, &view, 13.4, 7.6, 0.78, [82, 148, 100]);
    draw_plant(&p, &view, 2.2, 8.2, 0.64, [92, 158, 108]);
    draw_plant(&p, &view, 13.2, 10.6, 0.7, [88, 156, 106]);

    let mut ents: Vec<(f32, u8, usize)> = Vec::new();
    for (i, h) in humans.iter().enumerate() {
        ents.push((h.desk.0 + h.desk.1 + 1.9, 3, i));
        ents.push((h.pos.0 + h.pos.1, 0, i));
    }
    for (i, c) in cats.iter().enumerate() {
        ents.push((c.pos.0 + c.pos.1 + 0.3, 1, i));
    }
    ents.push((4.6, 2, 0));
    ents.push((17.7, 4, 0));
    ents.push((22.5, 5, 0));
    ents.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    for (_, kind, i) in ents {
        match kind {
            0 => {
                let h = &humans[i];
                draw_person(&p, &view, h, t);
            }
            1 => {
                let c = &cats[i];
                draw_cat(&p, &view, c, t, humans.iter().find(|h| h.id == c.human_id));
            }
            2 => draw_cat_room(&p, &view, t),
            3 => {
                let h = &humans[i];
                draw_desk(&p, &view, h, t);
            }
            4 => draw_pantry(&p, &view, t),
            _ => draw_gym(&p, &view, t),
        }
    }

    draw_plant(&p, &view, 8.6, 15.2, 0.82, [88, 154, 106]);
    draw_plant(&p, &view, 20.8, 14.6, 0.8, [96, 164, 112]);

    vignette(&p, rect);
    motes(&p, rect, t);

    for h in humans {
        let base = iso(&view, h.pos.0, h.pos.1, 0.0);
        let z = if h.seated { 18.0 } else { 60.0 };
        let anchor = iso(&view, h.pos.0, h.pos.1, z);
        name_chip(&p, anchor, &h.name, col(h.color), h.state);
        if !h.seated {
            p.text(
                Pos2::new(anchor.x, anchor.y + 12.0 * s),
                Align2::CENTER_CENTER,
                h.spot.label(),
                FontId::proportional(8.0),
                rgba(206, 210, 224, 150),
            );
        }
        if !h.bubble.trim().is_empty() {
            let lift = if h.seated { 53.0 } else { 69.0 };
            bubble(&p, Pos2::new(base.x, base.y - lift * s), &h.bubble, col(h.color));
        }
    }
    for c in cats {
        let cp = iso(&view, c.pos.0, c.pos.1, 0.0);
        if !c.bubble.trim().is_empty() {
            bubble(&p, Pos2::new(cp.x, cp.y - 29.0 * s), &c.bubble, col(c.color));
        } else {
            cat_name(&p, Pos2::new(cp.x, cp.y + 8.5 * s), &c.name, col(c.color));
        }
    }

    let hint = "scroll: zoom   drag: pan   double-click: reset";
    let hr = Rect::from_min_size(Pos2::new(rect.left() + 14.0, rect.bottom() - 34.0), Vec2::new(318.0, 21.0));
    p.rect_filled(hr, CornerRadius::same(6), rgba(10, 12, 20, 120));
    p.text(
        hr.center(),
        Align2::CENTER_CENTER,
        hint,
        FontId::proportional(10.5),
        rgba(164, 172, 194, 230),
    );
}

