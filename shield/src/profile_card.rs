//! (The same as `app/src/profile_card.rs` of the PC app, a little smaller.)
//! A profile's picture, cut out in Apple's rounded square, its lower end melting like glass under the name, and the four colours it fills the room with.

/// Points across.
pub const SIDE: usize = 480;
/// The corners, in parts of the side. (The glass over it, who.rs, has the same.)
pub const CORNER: f32 = 0.235;

/// Red, green, blue and how much of it there is, from 0 to 1; not multiplied.
type Point = [f32; 4];

pub struct Card {
    /// SIDE × SIDE, 4 bytes each.
    pub card: Vec<u8>,
    /// The colours there is most of.
    pub tones: [[u8; 3]; 4],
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
/// The same curve as the glass has (`outline` in the renderer's glass.rs).
fn outside(x: f32, y: f32) -> f32 {
    let e = (CORNER * 1.5287).min(0.5);
    let (qx, qy) = ((x - 0.5).abs() - 0.5 + e, (y - 0.5).abs() - 0.5 + e);
    if qx.min(qy) <= 0. {
        return qx.max(qy) - e;
    }
    let n = -1. / (1. - 0.29156 * (CORNER / e).min(1.)).log2();
    let (vx, vy) = (qx / e, qy / e);
    let far = (vx.powf(n) + vy.powf(n)).powf(1. / n);
    let steep = (vx / far).powf(n - 1.).hypot((vy / far).powf(n - 1.));
    e * (far - 1.) / steep
}

/// The four colours a picture is mostly made of, a little livelier than they are: they become light.
fn tones(small: &Sheet) -> [[u8; 3]; 4] {
    let apart = |a: &Point, b: &Point| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>();
    // (Colour counts for more than grey.)
    let weight = |point: &Point| {
        let (low, high) = (point[0].min(point[1]).min(point[2]), point[0].max(point[1]).max(point[2]));
        0.15 + (high - low) + 0.2 * high
    };
    let heaviest = |score: &dyn Fn(&Point) -> f32| *small.points.iter().max_by(|a, b| score(a).total_cmp(&score(b))).expect("a picture has points");
    let mut middles = vec![heaviest(&|point| weight(point))];
    while middles.len() < 4 {
        let next = heaviest(&|point| weight(point) * middles.iter().map(|middle| apart(point, middle)).fold(f32::MAX, f32::min));
        middles.push(next);
    }
    for _ in 0..8 {
        let mut sums = [([0f32; 3], 0f32); 4];
        for point in &small.points {
            let nearest = (0..4).min_by(|a, b| apart(point, &middles[*a]).total_cmp(&apart(point, &middles[*b]))).unwrap_or(0);
            let weight = weight(point);
            for i in 0..3 {
                sums[nearest].0[i] += point[i] * weight;
            }
            sums[nearest].1 += weight;
        }
        for (middle, (sum, many)) in middles.iter_mut().zip(sums) {
            if many > 0. {
                *middle = [sum[0] / many, sum[1] / many, sum[2] / many, 1.];
            }
        }
    }
    let most = |c: &[f32; 3]| c[0].max(c[1]).max(c[2]);
    let least = |c: &[f32; 3]| c[0].min(c[1]).min(c[2]);
    let mut lively: Vec<[f32; 3]> = middles
        .iter()
        .map(|point| {
            let grey = (point[0] + point[1] + point[2]) / 3.;
            std::array::from_fn(|c| (grey + (point[c] - grey) * 1.45).max(0.))
        })
        .collect();
    let shining = |c: &[f32; 3]| most(c) * (0.4 + most(c) - least(c));
    lively.sort_by(|a, b| shining(b).total_cmp(&shining(a)));
    // (A picture of one colour alone, or of none, still gets some life: its neighbours in the rainbow.)
    let lead = if most(&lively[0]) < 0.05 { [0.75, 0.80, 1.0] } else { lively[0].map(|value| value / most(&lively[0])) };
    let made: Vec<[f32; 3]> = lively
        .iter()
        .zip([0., 14., -20., 26.])
        .map(|(tone, turn)| {
            let high = most(tone).max(0.001);
            let to = high.clamp(0.5, 0.92);
            let colour = (high - least(tone)) / high;
            // Dark ones and grey ones take the first one's colour.
            let borrowed = (((0.55 - high) / 0.55).clamp(0., 1.) * 0.55).max((1. - colour / 0.35).clamp(0., 1.) * 0.45);
            let mixed: [f32; 3] = std::array::from_fn(|c| (tone[c] / high) * (1. - borrowed) + lead[c] * borrowed);
            turned(mixed, turn).map(|value| (value * to).clamp(0., 1.))
        })
        .collect();
    // The two brightest lie across from each other.
    [0, 2, 1, 3].map(|i| made[i].map(|value| (value * 255.) as u8))
}

/// The same colour, so many degrees further round the rainbow.
fn turned(c: [f32; 3], degrees: f32) -> [f32; 3] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (third, root) = ((1. - cos) / 3., sin / 3f32.sqrt());
    std::array::from_fn(|i| (c[i] * (cos + third) + c[(i + 1) % 3] * (third - root) + c[(i + 2) % 3] * (third + root)).max(0.))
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
    let some = sharp.smaller(side.min(280)).soft(2);
    let much = sharp.smaller(side.min(120)).soft(3);

    let mut card = Vec::with_capacity(SIDE * SIDE * 4);
    let step = 1. / SIDE as f32;
    // Which way is out.
    let out = |x: f32, y: f32| {
        let e = 0.004;
        let (nx, ny) = (outside(x + e, y) - outside(x - e, y), outside(x, y + e) - outside(x, y - e));
        let long = (nx * nx + ny * ny).sqrt().max(1e-6);
        (nx / long, ny / long)
    };
    let melted = |x: f32, y: f32| {
        // Glass from here down. Its rim bends what is behind it: the nearer the edge, the further in it looks.
        let glass = ease(0.60, 0.86, y);
        let depth = -outside(x, y);
        let rim = (1. - depth / 0.17).clamp(0., 1.);
        let bend = (1. - (1. - rim * rim).max(0.).sqrt()) * 0.42 * glass;
        let (nx, ny) = out(x, y);
        // A slow wave besides, so that it looks poured and not cut.
        let wave = ((x * 9.).sin() * 0.012 + (x * 17. + 1.3).sin() * 0.007) * glass;
        let (sx, sy) = (x - nx * bend, y - ny * bend - 0.05 * glass * glass + wave);
        let mut point = sharp.at(sx, sy);
        if glass > 0. {
            let blur = ease(0.66, 1.0, y);
            point = mix(point, some.at(sx, sy), (blur * 1.3).min(0.9));
            point = mix(point, much.at(sx, sy), (blur * 2. - 1.).max(0.) * 0.22);
        }
        // Darker under the words, and a line of light along the rim.
        let shade = 1. - 0.34 * ease(0.52, 0.80, y) * (1. - 0.35 * ease(0.90, 1.0, y));
        let light = (1. - depth / 0.007).clamp(0., 1.) * (0.10 + 0.32 * ease(0.55, 1., y));
        point.map(|value| value * shade + (1. - value * shade) * light)
    };
    for row in 0..SIDE {
        for column in 0..SIDE {
            // (Two points free all round: turned a little, a straight edge at the very end of an image would be ragged.)
            let place = |i: usize| ((i as f32 + 0.5) * step - 0.5) * SIDE as f32 / (SIDE as f32 - 4.) + 0.5;
            let (x, y) = (place(column), place(row));
            let far = outside(x, y);
            let there = (0.5 - far / step).clamp(0., 1.);
            if there <= 0. {
                card.extend([0; 4]);
                continue;
            }
            // All of it lies under thick, clear glass: its edge looks far in, each colour a little further than the last.
            let edge = (1. + far / 0.07).clamp(0., 1.);
            let point = if edge > 0. {
                let into = 0.055 * (1. - (1. - edge * edge).max(0.).sqrt());
                let (nx, ny) = out(x, y);
                let seen = |part: f32| melted(x - nx * into * part, y - ny * into * part);
                [seen(0.9)[0], seen(1.)[1], seen(1.1)[2], 1.]
            } else {
                melted(x, y)
            };
            for value in &point[..3] {
                card.push((value.clamp(0., 1.) * 255.) as u8);
            }
            card.push((there * 255.) as u8);
        }
    }
    Card { card, tones: tones(&sharp.smaller(side.min(24))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_has_round_corners_and_a_picture() {
        for (width, height) in [(1, 1), (30, 90), (300, 200), (700, 700)] {
            let made = make(&[200, 100, 50, 255].repeat(width * height), width, height);
            assert_eq!(made.card.len(), SIDE * SIDE * 4);
            assert_eq!(made.card[3], 0, "the corner is empty");
            let middle = (SIDE / 3 * SIDE + SIDE / 2) * 4;
            assert_eq!(made.card[middle + 3], 255);
            assert!(made.card[middle] > made.card[middle + 2]);
        }
    }

    #[test]
    fn its_colours_are_found() {
        // Half red, half blue, and one white point.
        let mut pixels = [[200, 20, 20, 255].repeat(200), [20, 20, 200, 255].repeat(200)].concat();
        pixels[..3].fill(255);
        let tones = make(&pixels, 20, 20).tones;
        assert!(tones.iter().any(|tone| tone[0] > 150 && tone[2] < 60), "{tones:?}");
        assert!(tones.iter().any(|tone| tone[2] > 150 && tone[0] < 60), "{tones:?}");
        // A black one still gives a little light.
        assert!(make(&[0, 0, 0, 255], 1, 1).tones[0][0] > 10);
    }
}
