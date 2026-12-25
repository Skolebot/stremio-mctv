//! mpv's table of scaling weights, as it should have been sent.
//!
//! A row of six weights fills two texels but for two numbers, and the mpv that
//! ships here (`mpv.lock.json`, June 2026) sends those as they were in memory.
//! They count for nothing, but a graphics card may let a NaN among them spoil
//! the texel beside it: a film then is black from its start to its end, with
//! sound and subtitles. mpv fills them itself since 72d43dc (September 2026);
//! this can go when the mpv here is newer than that.

use std::{
    ffi::{CStr, c_int, c_void},
    sync::atomic::{AtomicPtr, Ordering},
};

type TexImage2D = unsafe extern "system" fn(
    u32,
    c_int,
    c_int,
    c_int,
    c_int,
    c_int,
    u32,
    u32,
    *const c_void,
);

static THE_DRIVERS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

const ROWS: usize = 256;
const ROW: usize = 8;

/// The function that mpv is given for a name, which is the driver's but for one.
pub(crate) fn instead_of(name: &CStr, found: *const c_void) -> *const c_void {
    if name != c"glTexImage2D" || found.is_null() {
        return found;
    }
    THE_DRIVERS.store(found.cast_mut(), Ordering::Release);
    tex_image_2d as *const c_void
}

#[expect(clippy::too_many_arguments, reason = "it is OpenGL's")]
unsafe extern "system" fn tex_image_2d(
    target: u32,
    level: c_int,
    internal_format: c_int,
    width: c_int,
    height: c_int,
    border: c_int,
    format: u32,
    kind: u32,
    pixels: *const c_void,
) {
    // SAFETY: mpv only has this function after `instead_of` has kept the driver's.
    let the_drivers = unsafe {
        std::mem::transmute::<*mut c_void, TexImage2D>(THE_DRIVERS.load(Ordering::Acquire))
    };
    let a_table = (width, height) == (2, ROWS as c_int)
        && (format, kind) == (glow::RGBA, glow::FLOAT)
        // (With a buffer bound it would be a place in that, not in memory.)
        && pixels.addr() > 0xffff
        && pixels.cast::<f32>().is_aligned();
    let mended = a_table
        // SAFETY: That many numbers are read by the driver too.
        .then(|| unsafe { std::slice::from_raw_parts(pixels.cast::<f32>(), ROWS * ROW) })
        .and_then(mend);
    let pixels = mended.as_ref().map_or(pixels, |table| table.as_ptr().cast());
    // SAFETY: These are mpv's own arguments; the table lives until after the call.
    unsafe {
        the_drivers(target, level, internal_format, width, height, border, format, kind, pixels);
    }
}

/// The table with its two spare columns filled, if it is one with six weights to a row.
fn mend(sent: &[f32]) -> Option<Vec<f32>> {
    let mut rows = sent.as_chunks::<ROW>().0.to_vec();
    // Weights add up to one. Where eight are used, the first six don't.
    if !rows.iter().all(|row| (row[..6].iter().sum::<f32>() - 1.0).abs() < 1e-3) {
        return None;
    }
    for row in &mut rows {
        row[6] = row[2];
        row[7] = row[3];
    }
    Some(rows.into_flattened())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spare_numbers_are_filled_with_their_neighbours() {
        let row = [0.01, -0.06, 0.55, 0.56, -0.07, 0.01, f32::NAN, 3.0e38];
        let mended = mend(&row.repeat(ROWS)).expect("six weights");
        assert_eq!(mended.len(), ROWS * ROW);
        for row in mended.as_chunks::<ROW>().0 {
            assert_eq!(row, &[0.01, -0.06, 0.55, 0.56, -0.07, 0.01, 0.55, 0.56]);
        }
    }

    #[test]
    fn eight_weights_are_left_alone() {
        let whole = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        let between = [-0.02, 0.05, -0.13, 0.6, 0.6, -0.13, 0.05, -0.02];
        let mut table = whole.repeat(ROWS / 2);
        table.extend(between.repeat(ROWS / 2));
        assert!(mend(&table).is_none());
    }

    #[test]
    fn only_that_one_function_is_ours() {
        let theirs = std::ptr::dangling::<c_void>();
        assert_eq!(instead_of(c"glTexSubImage2D", theirs), theirs);
        assert_ne!(instead_of(c"glTexImage2D", theirs), theirs);
        assert!(instead_of(c"glTexImage2D", std::ptr::null()).is_null());
    }
}
