//! Makes a picture smaller and keeps it sharp. The graphics card only looks at the four pixels nearest to
//! each point, which loses fine lines when a poster is drawn at half its size; here every pixel counts.

use slint::{Rgba8Pixel, SharedPixelBuffer};

/// Weights are whole numbers with this many bits behind the point.
const BITS: u32 = 14;

/// Which of the old pixels make one new pixel, and how much of each.
struct Mix {
    from: usize,
    weights: Vec<i32>,
}

/// Lanczos with two lobes: about the sharpest there is without visible echoes along edges.
fn kernel(x: f32) -> f32 {
    let x = x.abs();
    if x < 1e-4 {
        return 1.0;
    }
    if x >= 2.0 {
        return 0.0;
    }
    let angle = std::f32::consts::PI * x;
    2.0 * angle.sin() * (angle / 2.0).sin() / (angle * angle)
}

fn mixes(old: usize, new: usize) -> Vec<Mix> {
    let ratio = old as f32 / new as f32;
    let wide = ratio.max(1.0);
    (0..new)
        .map(|index| {
            let middle = (index as f32 + 0.5) * ratio - 0.5;
            let from = (middle - 2.0 * wide).ceil().max(0.0) as usize;
            let to = ((middle + 2.0 * wide).floor() as usize).min(old - 1);
            let shares = (from..=to)
                .map(|at| kernel((at as f32 - middle) / wide))
                .collect::<Vec<_>>();
            let sum = shares.iter().sum::<f32>();
            let one = (1 << BITS) as f32;
            let mut weights = shares
                .iter()
                .map(|share| (share / sum * one).round() as i32)
                .collect::<Vec<_>>();
            // Rounding must not make a white picture grey.
            let missing = (1 << BITS) - weights.iter().sum::<i32>();
            let middle = weights.len() / 2;
            weights[middle] += missing;
            Mix { from, weights }
        })
        .collect()
}

fn settle(sum: i32) -> u8 {
    ((sum + (1 << (BITS - 1))) >> BITS).clamp(0, 255) as u8
}

/// The picture at `width` × `height`.
pub fn shrink(
    picture: &SharedPixelBuffer<Rgba8Pixel>,
    width: u32,
    height: u32,
) -> SharedPixelBuffer<Rgba8Pixel> {
    let (old_width, old_height) = (picture.width() as usize, picture.height() as usize);
    let (new_width, new_height) = (width.max(1) as usize, height.max(1) as usize);
    let mut result = SharedPixelBuffer::<Rgba8Pixel>::new(new_width as u32, new_height as u32);
    if old_width == 0 || old_height == 0 {
        return result;
    }
    let old = picture.as_bytes();
    let across = mixes(old_width, new_width);
    let line_bytes = old_width * 4;
    let mut sums = vec![0_i32; line_bytes];
    let mut line = vec![0_u8; line_bytes];
    let new_lines = result.make_mut_bytes().chunks_exact_mut(new_width * 4);
    for (mix, new_line) in mixes(old_height, new_height).iter().zip(new_lines) {
        // Up and down first, whole lines at a time; then along the line that comes out.
        sums.fill(0);
        for (at, weight) in mix.weights.iter().enumerate() {
            let start = (mix.from + at) * line_bytes;
            for (sum, part) in sums.iter_mut().zip(&old[start..start + line_bytes]) {
                *sum += i32::from(*part) * weight;
            }
        }
        for (part, sum) in line.iter_mut().zip(&sums) {
            *part = settle(*sum);
        }
        for (mix, pixel) in across.iter().zip(new_line.as_chunks_mut::<4>().0) {
            let mut sum = [0_i32; 4];
            let parts = &line[mix.from * 4..(mix.from + mix.weights.len()) * 4];
            for (old, weight) in parts.as_chunks::<4>().0.iter().zip(&mix.weights) {
                for channel in 0..4 {
                    sum[channel] += i32::from(old[channel]) * weight;
                }
            }
            *pixel = sum.map(settle);
        }
    }
    result
}

/// The largest size inside `room` with the picture's own shape, or none if it fits already.
pub fn fitting(size: (u32, u32), room: (u32, u32)) -> Option<(u32, u32)> {
    let (width, height) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let scale = (room.0 as f32 / width).min(room.1 as f32 / height);
    (scale < 0.9).then(|| {
        (
            (width * scale).round().max(1.0) as u32,
            (height * scale).round().max(1.0) as u32,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(width: u32, height: u32, color: [u8; 4]) -> SharedPixelBuffer<Rgba8Pixel> {
        let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
        for pixel in picture.make_mut_bytes().as_chunks_mut::<4>().0 {
            *pixel = color;
        }
        picture
    }

    #[test]
    fn one_color_stays_that_color() {
        for color in [[255, 255, 255, 255], [0, 0, 0, 255], [17, 130, 201, 255]] {
            let small = shrink(&plain(500, 750, color), 265, 397);
            assert_eq!((small.width(), small.height()), (265, 397));
            assert!(small.as_bytes().as_chunks::<4>().0.iter().all(|pixel| *pixel == color));
        }
    }

    #[test]
    fn a_gradient_keeps_its_ends_and_order() {
        let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(256, 4);
        for (index, pixel) in picture.make_mut_bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let shade = (index % 256) as u8;
            *pixel = [shade, shade, shade, 255];
        }
        let small = shrink(&picture, 64, 1);
        let shades = small.as_bytes().as_chunks::<4>().0.iter().map(|pixel| pixel[0]).collect::<Vec<_>>();
        assert!(shades.is_sorted());
        assert!(shades[0] < 4 && shades[63] > 251);
    }

    #[test]
    fn odd_sizes_dont_fall_over() {
        for (old, new) in [((1, 1), (1, 1)), ((3, 900), (1, 40)), ((901, 2), (33, 1)), ((5, 5), (9, 9))] {
            let small = shrink(&plain(old.0, old.1, [9, 9, 9, 9]), new.0, new.1);
            assert_eq!((small.width(), small.height()), new);
        }
    }

    #[test]
    fn it_fits_the_room_in_its_own_shape() {
        assert_eq!(fitting((500, 750), (444, 398)), Some((265, 398)));
        assert_eq!(fitting((1280, 720), (444, 398)), Some((444, 250)));
        // Only a little larger: left alone.
        assert_eq!(fitting((280, 420), (444, 398)), None);
        assert_eq!(fitting((100, 100), (444, 398)), None);
    }
}
