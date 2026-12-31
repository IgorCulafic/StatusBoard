//! What the workers get up to. Each draws its props and the working arm into a
//! 30 x 20 cell scene; the character stands on the left, the floor is row 18.

use crate::characters::{INK, WHITE};
use crate::workshop::{Pen, noise};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chore {
    Hammer,
    Saw,
    Solder,
    Weld,
    Type,
    Paint,
    Laundry,
    Television,
    Rocket,
    Paperwork,
    Cooking,
    Gardening,
    Weights,
    Sweeping,
    Reading,
    Coffee,
    Chemistry,
    Fishing,
    Digging,
    Guitar,
    Telescope,
    Juggling,
    Eavesdropping,
    Wiretapping,
    Spying,
    Hacking,
    Sleeping,
    Detecting,
    SafeCracking,
    Hiding,
}

use Chore::*;
pub const CHORES: [Chore; 30] = [
    Hammer, Saw, Solder, Weld, Type, Paint, Laundry, Television, Rocket, Paperwork, Cooking, Gardening, Weights,
    Sweeping, Reading, Coffee, Chemistry, Fishing, Digging, Guitar, Telescope, Juggling,
    Eavesdropping, Wiretapping, Spying, Hacking, Sleeping, Detecting, SafeCracking, Hiding,
];

/// Who is doing it: enough to draw an arm and to dress them.
pub struct Who {
    pub rgb: u32,
    /// The body's edges on the arm's row, and its widest columns.
    pub left: i32,
    pub reach: i32,
    pub span: (i32, i32),
    pub face: (i32, i32, i32, i32),
    pub crown: (i32, i32),
    /// Scene row of the character's first body row.
    pub top: i32,
    pub t: f32,
    pub seed: u64,
}

const WOOD: u32 = 0xB07A44;
const WOOD_DARK: u32 = 0x74492A;
const STEEL: u32 = 0xC9D2E0;
const IRON: u32 = 0x6B7488;
const BOARD: u32 = 0x2F9E62;
const GOLD: u32 = 0xF2CD5C;
const SPARK: u32 = 0xFFE27A;
const ARC: u32 = 0xEAF8FF;
const BLUE: u32 = 0x5EA8FF;
const SKY: u32 = 0x5EC8FF;
const SMOKE: u32 = 0xAAB3C5;
const RED: u32 = 0xE0524A;
const FLAME: u32 = 0xFF7A3C;
const PINK: u32 = 0xF58FB0;
const PURPLE: u32 = 0xA98BFA;
const GREEN: u32 = 0x4ADE80;
const BRIGHTS: [u32; 5] = [0xD97757, SKY, BOARD, GOLD, PURPLE];

fn bright(i: u64) -> u32 {
    BRIGHTS[(i % 5) as usize]
}

/// A straight run of pixels.
fn line(p: &Pen, (x0, y0): (i32, i32), (x1, y1): (i32, i32), rgb: u32) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for i in 0..=steps {
        let f = i as f32 / steps as f32;
        let x = x0 as f32 + (x1 - x0) as f32 * f;
        let y = y0 as f32 + (y1 - y0) as f32 * f;
        p.dot(x.round() as i32, y.round() as i32, rgb);
    }
}

/// The working arm, from the body to a hand at (x, y).
fn hand(p: &Pen, w: &Who, x: i32, y: i32) {
    let from = w.reach + 2;
    p.r(from, 12, (x - from + 1).max(1), 1, w.rgb);
    p.r(x, y.min(12), 1, (12 - y).abs() + 1, w.rgb);
    p.r(x, y, 2, 2, w.rgb);
}

/// A table with its top at row `y`.
fn table(p: &Pen, x: i32, y: i32, width: i32) {
    p.r(x, y, width, 1, WOOD);
    p.r(x + 1, y + 1, 1, 17 - y, WOOD_DARK);
    p.r(x + width - 2, y + 1, 1, 17 - y, WOOD_DARK);
}

pub fn draw(chore: Chore, p: &Pen, w: &Who) {
    let t = w.t;
    match chore {
        Hammer => hammer(p, w, t),
        Saw => saw(p, w, t),
        Solder => solder(p, w, t),
        Weld => weld(p, w, t),
        Type => typing(p, w, t),
        Paint => paint(p, w, t),
        Laundry => laundry(p, w, t),
        Television => television(p, w, t),
        Rocket => rocket(p, w, t),
        Paperwork => paperwork(p, w, t),
        Cooking => cooking(p, w, t),
        Gardening => gardening(p, w, t),
        Weights => weights(p, w, t),
        Sweeping => sweeping(p, w, t),
        Reading => reading(p, w, t),
        Coffee => coffee(p, w, t),
        Chemistry => chemistry(p, w, t),
        Fishing => fishing(p, w, t),
        Digging => digging(p, w, t),
        Guitar => guitar(p, w, t),
        Telescope => telescope(p, w, t),
        Juggling => juggling(p, w, t),
        Eavesdropping => eavesdropping(p, w, t),
        Wiretapping => wiretapping(p, w, t),
        Spying => spying(p, w, t),
        Hacking => hacking(p, w, t),
        Sleeping => sleeping(p, w, t),
        Detecting => detecting(p, w, t),
        SafeCracking => safe_cracking(p, w, t),
        Hiding => hiding(p, w, t),
    }
}

fn hammer(p: &Pen, w: &Who, t: f32) {
    table(p, 18, 14, 11);
    p.r(23, 12, 1, 2, STEEL);
    p.r(22, 11, 3, 1, STEEL);
    let k = (t / 0.8).fract();
    hand(p, w, 15, 11);
    if k < 0.45 {
        line(p, (16, 10), (19, 7), WOOD);
        p.r(18, 4, 4, 3, IRON);
    } else if k < 0.6 {
        line(p, (17, 11), (20, 9), WOOD);
        p.r(20, 6, 3, 4, IRON);
    } else {
        p.r(17, 10, 5, 1, WOOD);
        p.r(22, 7, 3, 4, IRON);
        let q = (k - 0.6) / 0.4;
        for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.4, -0.3), (1.4, -0.3)] {
            let (x, y) = (23.0 + dx * (2.0 + 4.0 * q), 10.0 + dy * 4.0 * q);
            p.a(x as i32, y as i32, 1, 1, SPARK, 1.0 - q);
        }
    }
}

fn saw(p: &Pen, w: &Who, t: f32) {
    p.r(19, 13, 10, 2, WOOD);
    for x in [21, 26] {
        p.r(x, 15, 1, 3, WOOD_DARK);
        p.r(x - 1, 15, 3, 1, WOOD_DARK);
    }
    let k = (t / 0.7).fract();
    let o = ((1.0 - (2.0 * k - 1.0).abs()) * 3.99) as i32;
    p.r(19 + o, 9, 8, 3, STEEL);
    for i in 0..4 {
        p.dot(19 + o + i * 2, 12, STEEL);
    }
    p.r(17 + o, 8, 2, 4, RED);
    hand(p, w, 16 + o, 10);
    for i in 0..4 {
        let q = (t * 1.6 + i as f32 * 0.25).fract();
        p.a(22 + i, 15 + (q * 3.0) as i32, 1, 1, GOLD, 1.0 - q * 0.6);
    }
}

fn solder(p: &Pen, w: &Who, t: f32) {
    table(p, 17, 16, 13);
    p.r(18, 14, 11, 2, BOARD);
    for x in [19, 21, 23, 27] {
        p.dot(x, 14, GOLD);
    }
    p.r(25, 12, 3, 2, INK);
    p.dot(25, 12, IRON);
    let dip = i32::from((t * 0.9).fract() < 0.15);
    hand(p, w, 16, 9 - dip);
    p.r(17, 9 - dip, 3, 2, BLUE);
    line(p, (20, 11 - dip), (22, 12 - dip), STEEL);
    p.dot(23, 13 - dip, if (t * 6.0).fract() < 0.5 { FLAME } else { SPARK });
    for i in 0..3 {
        let q = (t * 0.55 + i as f32 / 3.0).fract();
        let x = 23.0 + (q * 7.0 + i as f32 * 2.0).sin() * 1.3;
        let size = 1 + i32::from(q > 0.5);
        p.a(x.round() as i32, 11 - (q * 9.0) as i32, size, size, SMOKE, 0.8 * (1.0 - q));
    }
}

fn weld(p: &Pen, w: &Who, t: f32) {
    let flicker = noise(w.seed, (t * 18.0) as u64);
    p.a(19, 11, 9, 7, SKY, 0.07 + 0.12 * flicker);
    p.r(18, 15, 5, 2, STEEL);
    p.r(24, 15, 5, 2, IRON);
    p.r(20, 17, 1, 1, IRON);
    p.r(26, 17, 1, 1, IRON);
    hand(p, w, 16, 10);
    p.r(17, 10, 2, 2, IRON);
    line(p, (19, 11), (22, 14), STEEL);
    let reach = 1 + i32::from(flicker > 0.6);
    p.r(23 - reach, 15 - reach, reach * 2, reach + 1, SKY);
    p.r(22, 14, 2, 1, ARC);
    p.dot(23, 13 - i32::from(flicker > 0.4), ARC);
    for i in 0..9 {
        let life = t * 1.5 + noise(w.seed, i);
        let (q, round) = (life.fract(), life as u64);
        let vx = (noise(i, round) - 0.5) * 16.0;
        let vy = -5.0 - 7.0 * noise(round, i);
        let (x, y) = (23.0 + vx * q, 14.0 + vy * q + 15.0 * q * q);
        if y < 18.0 {
            p.a(x as i32, y as i32, 1, 1, if q < 0.4 { ARC } else { SPARK }, 1.0 - q * 0.5);
        }
    }
    // The mask goes on over the face.
    let (fx, fy, fw, fh) = w.face;
    let (x, y) = (1 + fx, fy + w.top);
    p.r(x, y, fw, fh + 1, IRON);
    p.r(x + 1, y + 2, fw - 2, 1, INK);
    p.dot(x + 2 + i32::from((t * 17.0).fract() < 0.5), y + 2, SKY);
}

fn typing(p: &Pen, w: &Who, t: f32) {
    table(p, 17, 14, 13);
    p.r(20, 3, 10, 9, IRON);
    p.r(21, 4, 8, 7, INK);
    p.r(24, 12, 2, 2, IRON);
    let first = (t * 3.0) as u64;
    for row in 0..3 {
        let n = first + row;
        let indent = (noise(w.seed, n) * 3.0) as i32;
        let width = 2 + (noise(n, w.seed) * 4.0) as i32;
        let colour = [BOARD, SKY, GOLD][(n % 3) as usize];
        p.r(22 + indent, 5 + 2 * row as i32, width.min(6 - indent), 1, colour);
    }
    p.r(17, 13, 6, 1, STEEL);
    let tap = i32::from((t * 7.0).fract() < 0.5);
    hand(p, w, 16, 11 + tap);
    p.r(20, 12 - tap, 2, 1, w.rgb);
}

fn paint(p: &Pen, w: &Who, t: f32) {
    for x in [21, 28] {
        p.r(x, 14, 1, 4, WOOD_DARK);
    }
    p.r(19, 2, 11, 12, WOOD);
    p.r(20, 3, 9, 10, WHITE);
    let strokes = (t * 2.0) as u64;
    let picture = strokes / 16;
    for i in 0..strokes % 16 {
        let x = 20 + (noise(w.seed ^ picture, i) * 7.0) as i32;
        let y = 3 + (noise(i, w.seed ^ picture) * 9.0) as i32;
        p.r(x, y, 3 - (i % 2) as i32, 1, bright(i + picture));
    }
    let sweep = ((t * 3.0).sin() * 2.0).round() as i32;
    hand(p, w, 15, 10 + sweep / 2);
    line(p, (17, 10 + sweep / 2), (18, 9 + sweep), WOOD);
    p.r(19, 8 + sweep, 1, 2, bright(picture));
}

fn laundry(p: &Pen, w: &Who, t: f32) {
    // A basket of washing still to do.
    p.r(25, 12, 2, 2, BLUE);
    p.r(27, 11, 2, 2, PINK);
    p.r(24, 13, 6, 5, WOOD);
    for y in [14, 16] {
        for x in [25, 27] {
            p.dot(x, y, WOOD_DARK);
        }
    }
    let k = (t / 2.6).fract();
    let shirt = (t / 2.6) as u64;
    let folded = shirt % 4;
    for i in 0..folded {
        p.r(17, 17 - i as i32, 4, 1, bright(shirt - folded + i));
    }
    let rgb = bright(shirt);
    if k < 0.4 {
        hand(p, w, 15, 8);
        p.r(17, 8, 6, 7, rgb);
        p.r(16, 8, 1, 3, rgb);
        p.r(23, 8, 1, 3, rgb);
        p.r(19, 8, 2, 1, INK);
    } else if k < 0.7 {
        hand(p, w, 15, 10);
        p.r(17, 10, 4, 4, rgb);
        p.r(19, 10, 1, 4, INK);
    } else {
        let fall = ((k - 0.7) / 0.3 * (5 - folded as i32) as f32) as i32;
        hand(p, w, 15, 11);
        p.r(17, 12 + fall, 4, 1, rgb);
    }
}

fn television(p: &Pen, w: &Who, t: f32) {
    table(p, 18, 15, 12);
    p.r(19, 5, 11, 10, IRON);
    p.r(20, 6, 9, 8, INK);
    line(p, (22, 2), (23, 4), IRON);
    line(p, (27, 2), (25, 4), IRON);
    let channel = ((t / 4.0) as u64 + w.seed) % 3;
    let glow = match channel {
        0 => {
            // A sunset.
            p.r(20, 6, 9, 5, 0x3B4C9B);
            p.r(20, 11, 9, 3, 0x1F6FB2);
            let sun = ((t * 0.4).fract() * 4.0) as i32;
            p.r(23, 7 + sun, 3, 3, FLAME);
            FLAME
        }
        1 => {
            // A ball game.
            let swing = |s: f32| 1.0 - (2.0 * (t * s).fract() - 1.0).abs();
            let (x, y) = (21 + (swing(0.7) * 6.0) as i32, 6 + (swing(1.1) * 7.0) as i32);
            p.dot(x, y, WHITE);
            p.r(20, (y - 1).clamp(6, 11), 1, 3, GREEN);
            p.r(28, (13 - y + 5).clamp(6, 11), 1, 3, GREEN);
            GREEN
        }
        _ => {
            // Colour bars.
            for (i, rgb) in [WHITE, GOLD, SKY, GREEN, PINK, RED, BLUE, PURPLE, IRON].into_iter().enumerate() {
                p.r(20 + i as i32, 6, 1, 8, rgb);
            }
            SKY
        }
    };
    p.a(17, 3, 13, 14, glow, 0.07);
    // Popcorn, one kernel at a time.
    p.r(15, 15, 3, 3, RED);
    p.r(16, 15, 1, 3, WHITE);
    p.r(15, 14, 3, 1, GOLD);
    let k = (t * 0.7).fract();
    if k < 0.5 {
        let q = k * 2.0;
        let x = 15.0 - 6.0 * q;
        let y = 13.0 - (q * std::f32::consts::PI).sin() * 4.0 - q;
        p.dot(x as i32, y as i32, SPARK);
    }
    hand(p, w, 15, 12 + i32::from(k < 0.5));
}

fn rocket(p: &Pen, w: &Who, t: f32) {
    let k = (t / 7.0).fract() * 7.0;
    p.r(19, 17, 10, 1, IRON);
    p.r(28, 7, 1, 10, STEEL);
    for y in [8, 11, 14] {
        p.r(27, y, 1, 1, STEEL);
    }
    // The launch button.
    p.r(16, 14, 3, 3, IRON);
    let pressed = (1.8..2.3).contains(&k);
    p.r(17, 13 + i32::from(pressed), 1, 1, RED);
    hand(p, w, 15, 11 + i32::from(pressed));
    if k < 2.0 && (k * 3.0).fract() < 0.5 {
        p.dot(28, 6, RED);
    }
    if k < 5.0 {
        let climb = if k < 2.0 { 0 } else { ((k - 2.0) * (k - 2.0) * 2.4) as i32 };
        let y = 7 - climb;
        p.r(23, y, 1, 1, RED);
        p.r(22, y + 1, 3, 2, RED);
        p.r(22, y + 3, 3, 5, WHITE);
        p.r(23, y + 4, 1, 2, SKY);
        p.r(21, y + 6, 1, 3, RED);
        p.r(25, y + 6, 1, 3, RED);
        p.r(22, y + 8, 3, 1, IRON);
        if k >= 2.0 {
            let long = 2 + i32::from((t * 14.0).fract() < 0.5);
            p.r(22, y + 9, 3, long, FLAME);
            p.r(23, y + 9, 1, long + 1, SPARK);
        }
    }
    if k >= 1.2 {
        for i in 0..6 {
            let q = (t * 0.9 + noise(w.seed, i)).fract();
            let x = 23.0 + (noise(i, w.seed) - 0.5) * 12.0 * q;
            let fade = if k > 5.5 { (7.0 - k) / 1.5 } else { 1.0 };
            p.a(x as i32, 16 - (q * 2.0) as i32, 2, 2, SMOKE, (1.0 - q) * fade);
        }
    }
}

fn paperwork(p: &Pen, w: &Who, t: f32) {
    table(p, 16, 14, 14);
    // The pile of finished forms grows, then gets carried off.
    let done = (t / 2.0) as i32 % 8;
    for i in 0..done {
        p.r(25, 13 - i, 4, 1, if i % 2 == 0 { WHITE } else { STEEL });
    }
    p.r(18, 13, 6, 1, WHITE);
    let k = (t / 2.0).fract();
    if k < 0.65 {
        // Writing.
        let x = 18 + (k * 7.0) as i32;
        let lift = i32::from((t * 9.0).fract() < 0.5);
        hand(p, w, 16, 10);
        line(p, (17, 9), (x, 12 - lift), BLUE);
        p.r(18, 13, (x - 18).clamp(0, 6), 1, IRON);
    } else if k < 0.85 {
        // Stamp it.
        hand(p, w, 17, 9);
        p.r(19, 10, 3, 2, WOOD_DARK);
        p.r(19, 12, 3, 1, RED);
    } else {
        // Send it to the pile.
        let q = (k - 0.85) / 0.15;
        hand(p, w, 16, 11);
        let x = 18.0 + 7.0 * q;
        let y = 12.0 - (q * std::f32::consts::PI).sin() * 6.0 - done as f32 * q;
        p.r(x as i32, y as i32, 4, 1, WHITE);
        p.dot(x as i32 + 1, y as i32, RED);
    }
}

fn cooking(p: &Pen, w: &Who, t: f32) {
    p.r(19, 14, 11, 4, IRON);
    for x in [21, 24, 27] {
        p.dot(x, 16, WHITE);
    }
    for i in 0..5 {
        let tall = 1 + i32::from(noise(w.seed + i as u64, (t * 10.0) as u64) > 0.5);
        p.r(21 + i, 14 - tall, 1, tall, if i % 2 == 0 { FLAME } else { GOLD });
    }
    let k = (t / 1.3).fract();
    let toss = if k < 0.6 { (k / 0.6 * std::f32::consts::PI).sin() } else { 0.0 };
    let pan = 12 - i32::from(toss > 0.0 && k < 0.15);
    hand(p, w, 15, pan - 1);
    p.r(17, pan, 3, 1, WOOD_DARK);
    p.r(20, pan, 8, 1, STEEL);
    p.r(21, pan - 1 - (toss * 8.0) as i32, 5, 1, GOLD);
    // A chef's hat.
    let (x, y) = (1 + w.crown.0, w.crown.1 + w.top);
    p.r(x - 2, y - 2, 5, 2, WHITE);
    p.r(x - 3, y - 5, 7, 3, WHITE);
    p.r(x - 2, y - 6, 2, 1, WHITE);
    p.r(x + 1, y - 6, 2, 1, WHITE);
}

fn gardening(p: &Pen, w: &Who, t: f32) {
    p.r(21, 14, 7, 1, 0xD0784C);
    p.r(22, 15, 5, 3, 0xB45F38);
    p.r(22, 14, 5, 1, WOOD_DARK);
    let grown = (t / 9.0 + noise(w.seed, 1)).fract();
    let tall = 1 + (grown * 8.0) as i32;
    p.r(24, 14 - tall, 1, tall, BOARD);
    if tall > 2 {
        p.r(22, 13 - tall / 2, 2, 1, GREEN);
        p.r(25, 12 - tall / 2, 2, 1, GREEN);
    }
    if grown > 0.65 {
        let y = 13 - tall;
        p.r(23, y - 1, 3, 3, PINK);
        p.dot(24, y, SPARK);
    }
    hand(p, w, 15, 8);
    p.r(16, 6, 4, 4, STEEL);
    p.r(17, 5, 2, 1, IRON);
    line(p, (20, 8), (22, 6), STEEL);
    for i in 0..3 {
        let q = (t * 1.8 + i as f32 / 3.0).fract();
        p.a(23 + i32::from(q > 0.5), 6 + (q * 8.0) as i32, 1, 1, SKY, 0.95);
    }
}

fn weights(p: &Pen, w: &Who, t: f32) {
    let k = (t / 1.6).fract();
    let lift = (1.0 - (2.0 * k - 1.0).abs()).clamp(0.0, 0.8) / 0.8;
    let bar = 11 - (lift * 8.0) as i32;
    p.r(0, bar, 16, 1, STEEL);
    for x in [0, 14] {
        p.r(x, bar - 2, 2, 5, IRON);
    }
    // Out from the body's sides, clear of the head, then up to the bar.
    let (left, right) = (1 + w.span.0, 1 + w.span.1);
    p.r(left, 12, w.left - w.span.0 + 1, 1, w.rgb);
    p.r(1 + w.reach, 12, w.span.1 - w.reach + 1, 1, w.rgb);
    for x in [left, right] {
        p.r(x, bar.min(12), 1, (12 - bar).abs() + 1, w.rgb);
        p.r(x - 1, bar, 3, 1, w.rgb);
    }
    if lift > 0.7 {
        for i in 0..2 {
            let q = (t * 1.5 + i as f32 * 0.5).fract();
            p.a(i * 14 + 1, 6 + (q * 5.0) as i32, 1, 1, SKY, 1.0 - q);
        }
    }
    // Spares on the rack.
    table(p, 19, 14, 10);
    for x in [20, 25] {
        p.r(x, 12, 1, 2, IRON);
        p.r(x + 1, 13, 2, 1, STEEL);
        p.r(x + 3, 12, 1, 2, IRON);
    }
}

fn sweeping(p: &Pen, w: &Who, t: f32) {
    let swing = (t * 3.5).sin();
    let x = 22 + (swing * 3.0).round() as i32;
    hand(p, w, 15, 10);
    line(p, (16, 10), (x, 15), WOOD);
    p.r(x - 2, 16, 5, 1, RED);
    p.r(x - 2, 17, 5, 1, GOLD);
    p.r(27, 17, 3, 1, IRON);
    p.r(28, 16, 1, 1, IRON);
    for i in 0..3 {
        let q = (t * 1.2 + i as f32 / 3.0).fract();
        p.a(x + 3 + (q * 3.0) as i32, 16 - (q * 3.0) as i32 - i, 1, 1, SMOKE, 1.0 - q);
    }
}

fn reading(p: &Pen, w: &Who, t: f32) {
    p.r(23, 3, 7, 15, WOOD_DARK);
    for shelf in 0..3 {
        let y = 4 + shelf * 5;
        for i in 0..5 {
            let n = (shelf * 5 + i) as u64;
            let tall = 3 + i32::from(noise(w.seed, n) > 0.4);
            p.r(24 + i, y + 4 - tall, 1, tall, bright(n + shelf as u64));
        }
        p.r(23, y + 4, 7, 1, WOOD);
    }
    hand(p, w, 14, 11);
    p.r(15, 9, 7, 5, RED);
    p.r(15, 9, 3, 4, WHITE);
    p.r(19, 9, 3, 4, WHITE);
    for y in [10, 12] {
        p.r(16, y, 2, 1, IRON);
        p.r(19, y, 2, 1, IRON);
    }
    let k = (t / 2.8).fract();
    if k > 0.85 {
        let q = (k - 0.85) / 0.15;
        p.r(21 - (q * 5.0) as i32, 8, 1, 4, STEEL);
    }
    // Reading glasses.
    let (fx, fy, fw, _) = w.face;
    let y = fy + w.top;
    p.r(1 + fx, y, fw, 1, INK);
    p.dot(1 + fx, y + 1, INK);
    p.dot(fx + fw, y + 1, INK);
}

fn coffee(p: &Pen, w: &Who, t: f32) {
    table(p, 17, 14, 13);
    p.r(24, 6, 5, 8, IRON);
    p.r(25, 7, 3, 2, INK);
    p.dot(25, 7, GREEN);
    p.r(24, 10, 2, 1, INK);
    let k = (t / 3.2).fract();
    // Sip, then set it down.
    let lifted = if k < 0.45 { 0.0 } else { ((k - 0.45) * 5.0).min((1.0 - k) * 5.0).clamp(0.0, 1.0) };
    let (x, y) = (20 - (lifted * 7.0) as i32, 12 - (lifted * 2.0) as i32);
    hand(p, w, (x - 2).max(w.reach + 2), y);
    p.r(x, y, 3, 2, WHITE);
    p.dot(x + 3, y, WHITE);
    p.r(x, y, 3, 1, WOOD_DARK);
    for i in 0..3 {
        let q = (t * 0.7 + i as f32 / 3.0).fract();
        let sway = ((q * 6.0 + i as f32).sin() * 1.2).round() as i32;
        p.a(x + 1 + sway, y - 2 - (q * 5.0) as i32, 1, 1, SMOKE, 1.0 - q);
    }
}

fn chemistry(p: &Pen, w: &Who, t: f32) {
    table(p, 16, 15, 14);
    // A flask on the boil.
    p.r(20, 8, 3, 1, STEEL);
    p.r(21, 9, 1, 3, STEEL);
    p.r(20, 12, 3, 1, GREEN);
    p.r(19, 13, 5, 1, GREEN);
    p.r(18, 14, 7, 1, GREEN);
    for i in 0..5 {
        let q = (t * 1.1 + noise(w.seed, i)).fract();
        p.a(20 + (noise(i, 3) * 3.0) as i32, 13 - (q * 11.0) as i32, 1, 1, if q < 0.2 { WHITE } else { GREEN }, 1.0 - q);
    }
    for (x, rgb) in [(26, PURPLE), (28, PINK)] {
        p.r(x, 10, 1, 5, STEEL);
        p.r(x, 12, 1, 3, rgb);
    }
    // Every so often: pop.
    let k = (t / 4.5).fract();
    if k > 0.82 {
        let q = (k - 0.82) / 0.18;
        for i in 0..8 {
            let angle = i as f32 * 0.785;
            let (x, y) = (21.0 + angle.cos() * q * 6.0, 6.0 + angle.sin() * q * 5.0);
            p.a(x as i32, y as i32, 2, 2, bright(i), 1.0 - q);
        }
    }
    hand(p, w, 15, 10 + i32::from((t * 2.0).fract() < 0.5));
}

fn fishing(p: &Pen, w: &Who, t: f32) {
    p.r(19, 16, 11, 2, 0x1F6FB2);
    for i in 0..5 {
        let x = 19 + (i * 2 + (t * 2.0) as i32) % 11;
        p.dot(x, 16, SKY);
    }
    hand(p, w, 15, 11);
    line(p, (16, 11), (26, 3), WOOD);
    let bob = i32::from((t * 1.3).sin() > 0.3);
    for y in 4..15 + bob {
        p.a(26, y, 1, 1, WHITE, 0.35);
    }
    p.r(26, 15 + bob, 1, 1, RED);
    let k = (t / 6.0).fract();
    if k > 0.8 {
        let q = (k - 0.8) / 0.2;
        let x = 20.0 + q * 6.0;
        let y = 16.0 - (q * std::f32::consts::PI).sin() * 8.0;
        p.r(x as i32, y as i32, 3, 2, FLAME);
        p.dot(x as i32 - 1, y as i32, FLAME);
        p.dot(x as i32 + 2, y as i32, INK);
    }
}

fn digging(p: &Pen, w: &Who, t: f32) {
    p.r(23, 17, 7, 1, WOOD_DARK);
    p.r(24, 16, 5, 1, WOOD);
    p.r(25, 15, 3, 1, WOOD_DARK);
    p.r(17, 17, 4, 1, INK);
    let k = (t / 1.4).fract();
    if k < 0.45 {
        hand(p, w, 15, 11);
        line(p, (16, 11), (19, 15), WOOD);
        p.r(18, 15, 3, 3, STEEL);
    } else {
        hand(p, w, 15, 9);
        line(p, (16, 9), (21, 8), WOOD);
        p.r(21, 7, 3, 3, STEEL);
        let q = (k - 0.45) / 0.55;
        for i in 0..5 {
            let s = i as f32 * 0.08;
            let x = 22.0 + (q + s) * 5.0;
            let y = 6.0 - ((q + s).min(1.0) * std::f32::consts::PI).sin() * 4.0 + (q + s) * 9.0;
            if y < 17.0 {
                p.dot(x as i32, y as i32, WOOD);
            }
        }
    }
}

fn guitar(p: &Pen, w: &Who, t: f32) {
    // Body held across the middle, neck pointing up and away.
    p.r(5, 13, 7, 4, 0xC0703C);
    p.r(6, 12, 3, 1, 0xC0703C);
    p.r(7, 14, 2, 2, INK);
    line(p, (12, 13), (19, 7), WOOD_DARK);
    line(p, (12, 14), (19, 8), WOOD_DARK);
    p.r(19, 5, 3, 3, WOOD_DARK);
    let strum = i32::from((t * 5.0).fract() < 0.5);
    p.r(9, 13 + strum, 2, 2, w.rgb);
    hand(p, w, 15, 9);
    for i in 0..4 {
        let q = (t * 0.6 + i as f32 / 4.0).fract();
        let x = 18.0 + (i as f32 * 3.0) + (q * 5.0).sin();
        let y = 11.0 - q * 10.0;
        let rgb = bright(i as u64 + w.seed % 5);
        p.a(x as i32, y as i32, 2, 2, rgb, 1.0 - q);
        p.a(x as i32 + 1, y as i32 - 3, 1, 3, rgb, 1.0 - q);
    }
}

fn telescope(p: &Pen, w: &Who, t: f32) {
    for i in 0..9 {
        let x = 14 + (noise(w.seed, i) * 16.0) as i32;
        let y = (noise(i, w.seed) * 7.0) as i32;
        let twinkle = 0.3 + 0.7 * (t * 2.0 + i as f32 * 1.7).sin().abs();
        p.a(x, y, 1, 1, WHITE, twinkle);
    }
    let k = (t / 5.0).fract();
    if k > 0.85 {
        let q = (k - 0.85) / 0.15;
        let (x, y) = (29 - (q * 14.0) as i32, (q * 6.0) as i32);
        line(p, (x, y), (x + 2, y - 1), SPARK);
    }
    line(p, (22, 12), (19, 17), WOOD);
    line(p, (22, 12), (25, 17), WOOD);
    line(p, (18, 13), (26, 7), IRON);
    line(p, (18, 14), (26, 8), STEEL);
    p.r(26, 5, 2, 4, IRON);
    p.dot(28, 5, SKY);
    hand(p, w, 15, 12);
}

fn juggling(p: &Pen, w: &Who, t: f32) {
    // Both hands out, three balls over the head.
    hand(p, w, 15, 11);
    p.r(0, 11, 2, 2, w.rgb);
    p.r(1, 12, w.left.max(1), 1, w.rgb);
    for i in 0..3 {
        let turn = (t * 0.75 + i as f32 / 3.0).fract() * 2.0;
        let (q, high) = if turn < 1.0 { (turn, 9.0) } else { (2.0 - turn, 2.0) };
        let x = 1.0 + 14.0 * q;
        let y = 9.0 - (q * std::f32::consts::PI).sin() * high;
        p.r(x as i32, y as i32, 2, 2, [RED, SKY, GOLD][i]);
    }
    // A bucket of spares.
    p.r(22, 13, 6, 5, IRON);
    for (x, rgb) in [(22, GREEN), (24, PINK), (26, PURPLE)] {
        p.r(x, 11, 2, 2, rgb);
    }
}

/// Scene position of the cell just under a hat.
fn head(w: &Who) -> (i32, i32) {
    (1 + w.crown.0, w.crown.1 + w.top)
}

fn eavesdropping(p: &Pen, w: &Who, t: f32) {
    // The wall, cut through, with a room on the far side.
    p.r(17, 1, 3, 17, 0x9A5B45);
    for y in (2..18).step_by(3) {
        p.r(17, y, 3, 1, 0x6E3F30);
        p.dot(17 + (y / 3) % 3, y + 1, 0x6E3F30);
    }
    let turn = (t / 1.6) as u64;
    let speaking = (turn % 2) as i32;
    for (i, rgb) in [(0, SKY), (1, PINK)] {
        let x = 21 + i * 5;
        let hop = i32::from(i == speaking && (t * 5.0).fract() < 0.5);
        p.r(x, 11 - hop, 4, 5, rgb);
        p.r(x, 16, 1, 2, rgb);
        p.r(x + 3, 16, 1, 2, rgb);
        p.dot(x + 1, 12 - hop, INK);
        p.dot(x + 2, 12 - hop, INK);
    }
    let x = 21 + speaking * 2;
    p.r(x, 3, 7, 5, WHITE);
    p.dot(22 + speaking * 5, 8, WHITE);
    let said = 1 + ((t / 1.6).fract() * 5.0) as i32;
    for (y, long) in [(4, 5), (6, 3 + speaking)] {
        p.r(x + 1, y, said.min(long), 1, IRON);
    }
    // A glass against the wall, to hear through it.
    hand(p, w, 14, 11);
    p.r(15, 10, 2, 4, 0xA9DDF5);
    p.r(16, 9, 1, 6, WHITE);
    for i in 0..2 {
        let q = (t * 0.9 + i as f32 * 0.5).fract();
        let far = (q * 3.0) as i32;
        p.a(15 - far, 9 - far, 1, 1, SPARK, 1.0 - q * 0.7);
    }
    // Did they really just say that?
    if turn % 4 == 3 {
        p.r(14, 1, 2, 4, GOLD);
        p.r(14, 6, 2, 1, GOLD);
    }
}

fn wiretapping(p: &Pen, w: &Who, t: f32) {
    // What is being said, as a trace.
    for i in 0..13 {
        let loud = noise(w.seed + i, (t * 9.0) as u64) * (0.4 + 0.6 * (t * 1.1 + i as f32 * 0.4).sin().abs());
        let tall = (loud * 3.5) as i32;
        p.r(17 + i as i32, 3 - tall / 2, 1, 1 + tall, GREEN);
    }
    // A tape recorder.
    table(p, 17, 15, 13);
    p.r(18, 7, 12, 8, IRON);
    p.r(19, 7, 10, 4, 0x363E55);
    p.r(18, 12, 12, 1, INK);
    let step = (t * 4.0) as i32 % 4;
    for x in [19, 25] {
        p.r(x + 1, 7, 2, 4, STEEL);
        p.r(x, 8, 4, 2, STEEL);
        let (dx, dy) = [(1, 7), (3, 8), (2, 10), (0, 9)][step as usize];
        p.dot(x + dx, dy, INK);
        let (dx, dy) = [(2, 10), (0, 9), (1, 7), (3, 8)][step as usize];
        p.dot(x + dx, dy, INK);
    }
    p.r(23, 11, 2, 1, WOOD_DARK);
    p.dot(28, 13, if (t * 1.2).fract() < 0.6 { RED } else { WOOD_DARK });
    for i in 0..3 {
        p.dot(20 + i * 2, 13, GOLD);
    }
    hand(p, w, 16, 12 + i32::from((t * 0.8).fract() < 0.3));
    // Headphones, nodding along.
    let (fx, fy, fw, _) = w.face;
    let (left, right, over) = (fx - 1, 1 + fx + fw, head(w).1 - 1);
    p.r(left + 1, over, right - left, 1, STEEL);
    for x in [left, right] {
        p.r(x, over + 1, 2, fy + w.top - over, STEEL);
        p.r(x, fy + w.top + 1, 2, 3, RED);
    }
}

fn spying(p: &Pen, w: &Who, t: f32) {
    // A lit window across the street.
    p.r(18, 2, 12, 16, 0x2B3553);
    p.r(17, 1, 13, 1, 0x3C486E);
    for (x, y) in [(19, 13), (23, 13), (27, 13)] {
        let lit = noise(x as u64, (t / 3.0) as u64) > 0.6;
        p.r(x, y, 2, 3, if lit { GOLD } else { 0x18203A });
    }
    p.r(20, 4, 9, 7, GOLD);
    // Somebody paces up and down with something under their arm.
    let k = (t / 6.0).fract();
    let (q, to_right) = if k < 0.5 { (k * 2.0, 1) } else { (2.0 - k * 2.0, 0) };
    let x = 20 + (q * 5.0) as i32;
    p.r(x + 1, 5, 2, 2, INK);
    p.r(x, 7, 4, 4, INK);
    p.r(x + to_right * 3, 8, 1, 2, RED);
    p.r(20, 4, 1, 7, RED);
    p.r(28, 4, 1, 7, RED);
    p.r(24, 4, 1, 7, WOOD_DARK);
    fedora(p, w, 0x6B5540, INK);
    // Binoculars, with a glint now and then.
    let (fx, fy, fw, _) = w.face;
    let (x, y, wide) = (1 + fx, fy + w.top + 1, ((fw - 1) / 2).max(1));
    for x in [x, x + fw - wide] {
        p.r(x, y, wide, 3, STEEL);
        p.r(x + i32::from(wide > 2), y + 1, (wide - 2).max(1), 1, SKY);
    }
    p.r(x + wide, y + 1, fw - 2 * wide, 1, IRON);
    let glint = (t / 2.4).fract();
    if glint < 0.12 {
        p.r(x + fw - 1, y - 1, 1, 3, WHITE);
        p.r(x + fw - 2, y, 3, 1, WHITE);
    }
    // All from behind a bush.
    let rustle = i32::from((t * 1.7).fract() < 0.25);
    p.r(0, 15, 16, 3, BOARD);
    for (i, x) in [0, 4, 8, 12].into_iter().enumerate() {
        p.r(x + rustle * (i as i32 % 2), 14, 3, 1, BOARD);
        p.dot(x + 1, 15 + i as i32 % 2, GREEN);
        p.dot(x + 3, 17, 0x1F6E45);
    }
}

fn fedora(p: &Pen, w: &Who, felt: u32, band: u32) {
    let (x, y) = head(w);
    p.r(x - 5, y - 1, 11, 1, felt);
    p.r(x - 3, y - 2, 7, 1, band);
    p.r(x - 3, y - 4, 7, 2, felt);
    p.r(x - 2, y - 5, 2, 1, felt);
    p.r(x + 1, y - 5, 2, 1, felt);
}

fn hacking(p: &Pen, w: &Who, t: f32) {
    table(p, 17, 15, 13);
    p.r(18, 2, 12, 11, IRON);
    p.r(19, 3, 10, 9, INK);
    p.r(23, 13, 2, 2, IRON);
    let k = (t / 6.0).fract();
    if k < 0.7 {
        // Code pouring down the screen.
        for i in 0..10 {
            let speed = 5.0 + 6.0 * noise(w.seed, i);
            let at = (t * speed + noise(i, 7) * 14.0) as i32 % 14;
            for tail in 0..5 {
                let y = at - tail;
                if (0..9).contains(&y) {
                    let rgb = if tail == 0 { WHITE } else { GREEN };
                    p.a(19 + i as i32, 3 + y, 1, 1, rgb, 1.0 - tail as f32 * 0.2);
                }
            }
        }
    } else {
        // The padlock springs open.
        let open = i32::from(k > 0.78);
        let rgb = if open == 1 { GREEN } else { RED };
        p.r(20, 7, 8, 5, rgb);
        p.r(23, 8, 2, 2, INK);
        p.r(21, 4 - open, 6, 1, rgb);
        p.r(21, 4 - open, 1, 3 + open, rgb);
        p.r(26, 4 - open, 1, 3 - open, rgb);
    }
    p.a(15, 1, 15, 15, GREEN, 0.05);
    p.r(17, 14, 6, 1, STEEL);
    let tap = i32::from((t * 8.0).fract() < 0.5);
    hand(p, w, 16, 12 + tap);
    p.r(20, 13 - tap, 2, 1, w.rgb);
    // Hood up, and a grinning mask over the face.
    const HOOD: u32 = 0x47536E;
    let (fx, fy, fw, fh) = w.face;
    let (x, y, over) = (1 + fx, fy + w.top, head(w).1 - 1);
    let tall = fh.max(5);
    p.r(x, over - 1, fw, 1, HOOD);
    p.r(x - 1, over, fw + 2, y - over, HOOD);
    p.r(x - 2, over + 1, 2, y + tall - over, HOOD);
    p.r(x + fw, over + 1, 2, y + tall - over, HOOD);
    p.r(x, y, fw, tall, WHITE);
    let eye = 1 + i32::from(fw >= 7);
    for (at, brow) in [(1, 1), (fw - 1 - eye, fw - 1 - eye)] {
        p.r(x + at, y + 1, eye, 1, INK);
        p.a(x + brow, y, eye, 1, PURPLE, 0.8);
    }
    p.dot(x, y + 2, PINK);
    p.dot(x + fw - 1, y + 2, PINK);
    p.dot(x + 1, y + 3, INK);
    p.dot(x + fw - 2, y + 3, INK);
    p.r(x + 2, y + 4, (fw - 4).max(1), 1, INK);
}

fn sleeping(p: &Pen, w: &Who, t: f32) {
    // Night outside.
    p.r(20, 0, 10, 8, WOOD);
    p.r(21, 1, 8, 6, 0x1B2550);
    p.r(26, 2, 2, 3, SPARK);
    p.dot(25, 1, SPARK);
    p.dot(25, 5, SPARK);
    for (i, (x, y)) in [(22, 2), (24, 3), (22, 5), (28, 6)].into_iter().enumerate() {
        p.a(x, y, 1, 1, WHITE, 0.3 + 0.7 * (t * 1.3 + i as f32 * 1.9).sin().abs());
    }
    // An alarm clock, ignored.
    table(p, 20, 14, 9);
    p.dot(22, 9, GOLD);
    p.dot(26, 9, GOLD);
    p.r(22, 10, 5, 4, RED);
    p.r(23, 11, 3, 2, WHITE);
    p.dot(24, 12, INK);
    p.dot(if t.fract() < 0.5 { 24 } else { 25 }, 11, INK);
    // A blanket that goes up and down.
    let breath = i32::from((t / 3.0).fract() < 0.5);
    p.r(0, 14 - breath, 16, 4 + breath, BLUE);
    p.r(0, 14 - breath, 16, 1, WHITE);
    for (i, x) in [1, 5, 9, 13].into_iter().enumerate() {
        p.r(x, 16 - (i as i32 % 2), 2, 2, if i % 2 == 0 { PURPLE } else { SKY });
    }
    // Nightcap, its tail over one side.
    let (x, y) = head(w);
    p.r(x - 4, y - 1, 9, 1, WHITE);
    p.r(x - 3, y - 2, 7, 1, PURPLE);
    p.r(x - 1, y - 3, 6, 1, PURPLE);
    p.r(x + 1, y - 4, 5, 1, PURPLE);
    p.r(x + 5, y - 3, 1, 2, PURPLE);
    p.r(x + 5, y - 1 + breath, 2, 2, WHITE);
    for i in 0..2 {
        let q = (t / 3.0 + i as f32 / 2.0).fract();
        let at = (15 + i32::from((q * 3.0).fract() < 0.5), 9 - (q * 12.0) as i32);
        for (dy, row) in ["####", "..#.", ".#..", "####"].iter().enumerate() {
            for (dx, c) in row.bytes().enumerate() {
                if c == b'#' {
                    p.a(at.0 + dx as i32, at.1 + dy as i32, 1, 1, WHITE, (q * 6.0).min(1.0) * (1.0 - q * 0.6));
                }
            }
        }
    }
}

fn detecting(p: &Pen, w: &Who, t: f32) {
    // A mouse hole, and the culprit.
    p.r(24, 10, 6, 8, 0x3A4260);
    p.r(25, 13, 4, 5, INK);
    p.r(26, 12, 2, 1, INK);
    let k = (t / 5.0).fract();
    let look = 1.0 - (2.0 * k - 1.0).abs();
    if look < 0.35 {
        p.r(26, 15, 3, 3, STEEL);
        p.dot(26, 14, PINK);
        p.dot(28, 14, PINK);
        p.dot(26, 16, INK);
        p.dot(28, 16, INK);
        p.dot(27, 17, PINK);
    }
    for i in 0..4 {
        p.dot(15 + i * 3, 17 - i % 2, GOLD);
    }
    // The glass goes along the trail and makes it bigger.
    let x = 16 + (look * 5.0) as i32;
    hand(p, w, x - 2, 9);
    line(p, (x - 1, 10), (x, 11), WOOD);
    p.a(x + 1, 12, 5, 5, SKY, 0.35);
    p.r(x + 1, 11, 5, 1, STEEL);
    p.r(x + 1, 17, 5, 1, STEEL);
    p.r(x, 12, 1, 5, STEEL);
    p.r(x + 6, 12, 1, 5, STEEL);
    p.r(x + 2, 14, 3, 2, GOLD);
    for at in [1, 3, 5] {
        p.dot(x + at, 12, GOLD);
    }
    if look > 0.8 {
        p.r(20, 2, 2, 4, SPARK);
        p.r(20, 7, 2, 1, SPARK);
    }
    // A checked cap with a peak at each end.
    let (hx, hy) = head(w);
    p.r(hx - 6, hy - 1, 13, 1, WOOD_DARK);
    for (dy, half) in [(2, 4), (3, 4), (4, 2)] {
        for dx in -half..=half {
            p.dot(hx + dx, hy - dy, if (dx + dy) % 2 == 0 { WOOD } else { 0x8E5F36 });
        }
    }
    p.r(hx, hy - 5, 1, 1, RED);
}

fn safe_cracking(p: &Pen, w: &Who, t: f32) {
    let k = (t / 7.0).fract();
    p.r(18, 5, 12, 12, IRON);
    p.r(19, 17, 2, 1, STEEL);
    p.r(27, 17, 2, 1, STEEL);
    if k < 0.7 {
        p.r(19, 6, 10, 10, 0x8089A0);
        p.r(28, 8, 1, 2, INK);
        p.r(28, 13, 1, 2, INK);
        // The dial, a few clicks one way, then the other.
        p.r(22, 8, 4, 6, STEEL);
        p.r(21, 9, 6, 4, STEEL);
        let turn = ((t * 0.9).sin() * 8.0).round() as i32;
        let (x, y) = [(23, 8), (25, 9), (26, 11), (25, 12), (23, 13), (22, 12), (21, 10), (22, 9)][turn.rem_euclid(8) as usize];
        p.dot(x, y, RED);
        p.r(23, 10, 2, 2, IRON);
        // Lamps for the numbers found so far.
        for i in 0..3 {
            p.dot(20 + i * 2, 6, if k > 0.2 * (i + 1) as f32 { GREEN } else { INK });
        }
        hand(p, w, 19, 11);
        line(p, (14, 9), (19, 14), RED);
        if (t * 3.0).fract() < 0.3 {
            p.dot(20, 3, SPARK);
            p.dot(23, 2, SPARK);
            p.dot(26, 3, SPARK);
        }
    } else {
        // Open, and full of treasure.
        let q = (k - 0.7) / 0.3;
        p.r(19, 6, 10, 10, INK);
        p.r(19, 14, 10, 2, GOLD);
        p.r(20, 12, 7, 2, GOLD);
        p.r(22, 10, 4, 2, SPARK);
        p.r(20, 8, 2, 2, SKY);
        p.r(26, 11, 2, 2, PINK);
        p.a(16, 3, 14, 14, SPARK, 0.16);
        for i in 0..5 {
            let s = (q * 2.0 + noise(w.seed, i)).fract();
            p.a(19 + (noise(i, 5) * 10.0) as i32, 9 - (s * 8.0) as i32, 1, 1, SPARK, 1.0 - s);
        }
        let cheer = i32::from((t * 4.0).fract() < 0.5);
        hand(p, w, 15, 7 + cheer);
    }
    // A woolly hat pulled well down.
    let (x, y) = head(w);
    const WOOL: u32 = 0x4B587A;
    p.r(x - 4, y - 1, 9, 2, 0x6C7BA3);
    p.r(x - 3, y - 3, 7, 2, WOOL);
    p.r(x - 1, y - 4, 3, 1, WOOL);
}

fn hiding(p: &Pen, w: &Who, t: f32) {
    // A guard walks up with a torch, turns round and leaves again.
    let k = (t / 7.0).fract();
    let near = 1.0 - (2.0 * k - 1.0).abs();
    let x = 26 - (near * 5.0) as i32;
    let coming = k < 0.55;
    let step = i32::from((t * 4.0).fract() < 0.5);
    p.r(x, 9, 4, 6, BLUE);
    p.r(x, 9, 4, 3, 0xE8C39E);
    p.r(x, 7, 4, 2, 0x33508F);
    p.r(if coming { x - 1 } else { x + 1 }, 8, 4, 1, 0x33508F);
    p.r(x, 15, 1, 3 - step, BLUE);
    p.r(x + 3, 15, 1, 2 + step, BLUE);
    let (eye, torch) = if coming { (x, x - 2) } else { (x + 3, x + 4) };
    p.dot(eye, 10, INK);
    p.r(torch, 12, 2, 1, STEEL);
    for i in 1..9 {
        let at = if coming { torch - i } else { torch + 1 + i };
        p.a(at, 12 - i / 3, 1, 1 + 2 * (i / 3), SPARK, 0.4 - 0.03 * i as f32);
    }
    // Nobody here, only a box. It gets up again when the guard has gone.
    let seen = (0.2..0.75).contains(&k);
    let lift = if seen { 0 } else { 3 + step };
    let top = w.top.min(8) - 1 - lift;
    let bottom = 17 - lift;
    p.r(0, top, 15, bottom - top + 1, 0xC1905A);
    p.r(0, top, 15, 1, 0xDDB27C);
    p.r(6, top, 3, 3, 0xE9D3A6);
    p.r(0, bottom, 15, 1, 0x93683B);
    p.r(14, top, 1, bottom - top + 1, 0x93683B);
    // This way up.
    p.r(11, bottom - 4, 1, 3, 0x74492A);
    p.r(10, bottom - 3, 3, 1, 0x74492A);
    // Eyes in the slot follow the guard.
    p.r(2, top + 4, 9, 2, INK);
    if (t * 0.4).fract() > 0.06 {
        let watch = i32::from(near > 0.4);
        for x in [4, 8] {
            p.r(x + watch, top + 4, 1, 2, WHITE);
        }
    }
}
