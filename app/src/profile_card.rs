//! A profile's picture as a card: Apple's rounded square, whose lower end melts like glass under the name,
//! and the colours it throws on what's around it.

/// Points across. (It's shown at half of it on most screens.)
pub const SIDE: usize = 600;
pub const GLOW: usize = 48;

/// Red, green, blue and how much of it there is, from 0 to 1; not multiplied.
type Point = [f32; 4];

pub struct Card {
    /// SIDE × SIDE, 4 bytes each.
    pub card: Vec<u8>,
    /// GLOW × GLOW, 4 bytes each: the same, far out of focus.
    pub glow: Vec<u8>,
}

struct Sheet {
    side: usize,
    points: Vec<Point>,
}

impl Sheet {
    fn at(&self, x: f32, y: f32) -> Point {
        let most = (self.side - 1) as f32;
        let (x, y) = ((x * self.side as f32 - 0.5).clamp(0., most), (y * self.side as f32 - 0.5).clamp(0., most));
        let (left, top) = (x as usize, y as usize);
        let (right, below) = ((left + 1).min(self.side - 1), (top + 1).min(self.side - 1));
        let (fx, fy) = (x - left as f32, y - top as f32);
        let [a, b, c, d] = [(left, top), (right, top), (left, below), (right, below)].map(|(x, y)| self.points[y * self.side + x]);
        std::array::from_fn(|i| (a[i] * (1. - fx) + b[i] * fx) * (1. - fy) + (c[i] * (1. - fx) + d[i] * fx) * fy)
    }

    /// Smaller, each point the middle of what it stands for.
    fn smaller(&self, side: usize) -> Self {
        let mut points = Vec::with_capacity(side * side);
        let edge = |i: usize| i * self.side / side;
        for y in 0..side {
            for x in 0..side {
                let (mut sum, mut many) = ([0f32; 4], 0f32);
                for sy in edge(y)..edge(y + 1).max(edge(y) + 1) {
                    for sx in edge(x)..edge(x + 1).max(edge(x) + 1) {
                        for (sum, value) in sum.iter_mut().zip(self.points[sy * self.side + sx]) {
                            *sum += value;
                        }
                        many += 1.;
                    }
                }
                points.push(sum.map(|value| value / many));
            }
        }
        Self { side, points }
    }

    /// Out of focus: the middle of the points around, three times over, first along and then down.
    fn soft(mut self, reach: usize) -> Self {
        for _ in 0..3 {
            for down in [false, true] {
                let mut next = self.points.clone();
                for line in 0..self.side {
                    let place = |i: usize| if down { i * self.side + line } else { line * self.side + i };
                    for i in 0..self.side {
                        let mut sum = [0f32; 4];
                        for j in 0..=2 * reach {
                            let at = (i + j).saturating_sub(reach).min(self.side - 1);
                            for (sum, value) in sum.iter_mut().zip(self.points[place(at)]) {
                                *sum += value;
                            }
                        }
                        next[place(i)] = sum.map(|value| value / (2 * reach + 1) as f32);
                    }
                }
                self.points = next;
            }
        }
        self
    }
}

fn ease(from: f32, to: f32, at: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mix(a: Point, b: Point, t: f32) -> Point {
    std::array::from_fn(|i| a[i] * (1. - t) + b[i] * t)
}

/// How far a place is outside Apple's rounded square (below 0: inside), in parts of its side.
fn outside(x: f32, y: f32) -> f32 {
    // (A superellipse in each corner: the straight edge goes over into it without a kink.)
    let (half, round) = (0.5, 0.27);
    let (dx, dy) = ((x - 0.5).abs() - (half - round), (y - 0.5).abs() - (half - round));
    if dx <= 0. || dy <= 0. {
        return dx.max(dy) - round;
    }
    (dx.powf(2.9) + dy.powf(2.9)).powf(1. / 2.9) - round
}

/// `pixels`: red, green, blue, there; `width` × `height`.
pub fn make(pixels: &[u8], width: usize, height: usize) -> Card {
    const BEHIND: [f32; 3] = [0.45, 0.47, 0.52];
    // The middle of the picture, a little above the middle when it's tall: faces are there.
    let side = width.min(height).max(1);
    let (left, top) = ((width - side) / 2, (height - side) / 3);
    let mut points = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let i = ((top + y) * width + left + x) * 4;
            let there = f32::from(pixels[i + 3]) / 255.;
            points.push([0, 1, 2, 3].map(|c| if c == 3 { 1. } else { f32::from(pixels[i + c]) / 255. * there + BEHIND[c] * (1. - there) }));
        }
    }
    let sharp = Sheet { side, points };
    let some = sharp.smaller(side.min(200)).soft(2);
    let much = sharp.smaller(side.min(100)).soft(4);

    let mut card = Vec::with_capacity(SIDE * SIDE * 4);
    let step = 1. / SIDE as f32;
    for row in 0..SIDE {
        for column in 0..SIDE {
            let (x, y) = ((column as f32 + 0.5) * step, (row as f32 + 0.5) * step);
            let far = outside(x, y);
            let there = (0.5 - far / step).clamp(0., 1.);
            if there <= 0. {
                card.extend([0; 4]);
                continue;
            }
            // Glass from here down. Its rim bends what is behind it: the nearer the edge, the further in it looks.
            let glass = ease(0.60, 0.86, y);
            let depth = -far;
            let rim = (1. - depth / 0.17).clamp(0., 1.);
            let bend = (1. - (1. - rim * rim).max(0.).sqrt()) * 0.42 * glass;
            let e = 0.004;
            let (nx, ny) = (outside(x + e, y) - outside(x - e, y), outside(x, y + e) - outside(x, y - e));
            let long = (nx * nx + ny * ny).sqrt().max(1e-6);
            // A slow wave besides, so that it looks poured and not cut.
            let wave = ((x * 9.).sin() * 0.012 + (x * 17. + 1.3).sin() * 0.007) * glass;
            let (sx, sy) = (x - nx / long * bend, y - ny / long * bend - 0.05 * glass * glass + wave);
            let mut point = sharp.at(sx, sy);
            if glass > 0. {
                let blur = ease(0.62, 0.97, y);
                point = mix(point, some.at(sx, sy), (blur * 1.6).min(1.));
                point = mix(point, much.at(sx, sy), (blur * 2. - 1.).max(0.) * 0.5);
            }
            // Darker under the words, and a line of light along the rim.
            let shade = 1. - 0.34 * ease(0.52, 0.80, y) * (1. - 0.35 * ease(0.90, 1.0, y));
            let light = (1. - depth / 0.007).clamp(0., 1.) * (0.10 + 0.32 * ease(0.55, 1., y));
            for value in &point[..3] {
                let value = value * shade;
                card.push(((value + (1. - value) * light) * 255.) as u8);
            }
            card.push((there * 255.) as u8);
        }
    }
    let glow = sharp.smaller(GLOW.min(side)).soft(3);
    let mut out = Vec::with_capacity(GLOW * GLOW * 4);
    for y in 0..GLOW {
        for x in 0..GLOW {
            let (x, y) = ((x as f32 + 0.5) / GLOW as f32, (y as f32 + 0.5) / GLOW as f32);
            let point = glow.at(x, y);
            let far = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt() * 2.;
            let grey = (point[0] + point[1] + point[2]) / 3.;
            // (Livelier than the picture, as light is.)
            out.extend(point[..3].iter().map(|value| ((grey + (value - grey) * 1.4).clamp(0., 1.) * 255.) as u8));
            out.push((ease(1., 0.05, far) * 255.) as u8);
        }
    }
    Card { card, glow: out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_has_round_corners_and_a_picture() {
        for (width, height) in [(1, 1), (30, 90), (300, 200), (700, 700)] {
            let made = make(&[200, 100, 50, 255].repeat(width * height), width, height);
            assert_eq!((made.card.len(), made.glow.len()), (SIDE * SIDE * 4, GLOW * GLOW * 4));
            assert_eq!(made.card[3], 0, "the corner is empty");
            let middle = (SIDE / 3 * SIDE + SIDE / 2) * 4;
            assert_eq!(made.card[middle + 3], 255);
            assert!(made.card[middle] > made.card[middle + 2]);
        }
    }
}
