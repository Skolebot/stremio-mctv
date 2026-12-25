//! How far a film is: mpv counts in seconds, Core in milliseconds.
//!
//! So do the account and all of Stremio's other apps. This program wrote
//! seconds there until 1.2.12: a film begun elsewhere went straight to its end
//! here, and one begun here was three seconds in there.

/// Below this a length can only be one of those seconds: nothing that is
/// watched is shorter than half a minute, and no film is longer than eight hours.
const SECONDS_BELOW: u64 = 30_000;

/// mpv's seconds, for Core.
pub fn for_core(seconds: f64) -> u64 {
    if seconds.is_finite() {
        (seconds.max(0.0) * 1_000.0).round() as u64
    } else {
        0
    }
}

/// Whether a title of the library still has this program's old seconds in it.
pub fn is_old(duration: u64) -> bool {
    (1..SECONDS_BELOW).contains(&duration)
}

/// Where a title of the library is, and how long it is, in seconds.
pub fn of_item(offset: u64, duration: u64) -> (f64, f64) {
    let unit = if is_old(duration) { 1.0 } else { 1_000.0 };
    (offset as f64 / unit, duration as f64 / unit)
}

/// Where to go on. One that was left in its last moments begins again.
pub fn resume(offset: u64, duration: u64) -> Option<f64> {
    let (at, whole) = of_item(offset, duration);
    (at >= 1.0 && (whole <= 0.0 || at < whole * 0.97)).then_some(at)
}

/// Minutes and hours as the add-ons write them ("49 min", "1h 32min"), in seconds.
pub fn of_runtime(text: &str) -> f64 {
    let mut seconds = 0.0;
    let mut number = String::new();
    for letter in text.chars() {
        if letter.is_ascii_digit() {
            number.push(letter);
        } else if letter == 'h' || letter == 'm' {
            let count = number.parse::<f64>().unwrap_or_default();
            number.clear();
            seconds += count * if letter == 'h' { 3_600.0 } else { 60.0 };
        } else if !letter.is_whitespace() {
            number.clear();
        }
    }
    seconds
}

/// An add-on that can't give the film plays a short one that says why. That
/// isn't how far you are, and its end isn't the film's.
pub fn is_a_message(length: f64, film: f64) -> bool {
    length > 0.0 && length < 125.0 && film > 600.0
}

/// Whether the film was over when the file ended. A connection that breaks ends it too.
pub fn was_over(at: f64, length: f64) -> bool {
    length <= 0.0 || at >= length - (length * 0.05).max(20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_gets_milliseconds() {
        assert_eq!(for_core(61.5), 61_500);
        assert_eq!(for_core(-3.0), 0);
        assert_eq!(for_core(f64::NAN), 0);
    }

    #[test]
    fn a_film_goes_on_where_it_was_left_whoever_wrote_it() {
        // 20 minutes into 45, by another Stremio and by this one's old versions.
        assert_eq!(resume(1_200_000, 2_700_000), Some(1_200.0));
        assert_eq!(resume(1_200, 2_700), Some(1_200.0));
        // Its last moments, its first, and one never begun.
        assert_eq!(resume(2_690_000, 2_700_000), None);
        assert_eq!(resume(1, 2_700_000), None);
        assert_eq!(resume(0, 0), None);
        assert_eq!(resume(600_000, 0), Some(600.0));
    }

    #[test]
    fn lengths_are_read_as_add_ons_write_them() {
        assert_eq!(of_runtime("49 min"), 2_940.0);
        assert_eq!(of_runtime("1h 32min"), 5_520.0);
        assert_eq!(of_runtime("2h"), 7_200.0);
        assert_eq!(of_runtime(""), 0.0);
    }

    #[test]
    fn a_message_is_told_from_a_film() {
        assert!(is_a_message(12.0, 2_700.0));
        assert!(!is_a_message(2_650.0, 2_700.0));
        assert!(!is_a_message(110.0, 120.0), "a short of its own");
        assert!(!is_a_message(110.0, 0.0), "nobody knows how long it is");
    }

    #[test]
    fn a_broken_connection_is_not_the_end() {
        assert!(was_over(2_690.0, 2_700.0));
        assert!(was_over(5.0, 0.0));
        assert!(!was_over(1_200.0, 2_700.0));
    }
}
