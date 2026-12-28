//! How long a film is and how much of it is left, the way Apple writes it: "2h 26m" in a line with other things,
//! "2 hr 26 min" where there is room.

/// Minutes and hours as the add-ons write them ("49 min", "1h 32min"), in minutes.
fn minutes_of(text: &str) -> u32 {
    let mut minutes = 0_u32;
    let mut number = String::new();
    for letter in text.chars() {
        if letter.is_ascii_digit() {
            number.push(letter);
        } else if letter == 'h' || letter == 'm' {
            let count = number.parse::<u32>().unwrap_or_default();
            number.clear();
            minutes = minutes.saturating_add(count.saturating_mul(if letter == 'h' { 60 } else { 1 }));
        } else if !letter.is_whitespace() {
            number.clear();
        }
    }
    minutes
}

/// The same in seconds; 0 when nothing is said.
pub fn of_runtime(text: &str) -> f64 {
    f64::from(minutes_of(text)) * 60.0
}

/// What an add-on says about how long it is, in Apple's short words. What can't be read stays as it is.
pub fn short(text: &str) -> String {
    match parts(text) {
        Some((0, minutes)) => format!("{minutes}m"),
        Some((hours, 0)) => format!("{hours}h"),
        Some((hours, minutes)) => format!("{hours}h {minutes}m"),
        None => text.trim().to_owned(),
    }
}

/// The same in the long words.
pub fn long(text: &str) -> String {
    parts(text).map_or_else(|| text.trim().to_owned(), |(hours, minutes)| in_words(u64::from(hours) * 60 + u64::from(minutes)))
}

/// "1 hr 12 min"
pub fn in_words(minutes: u64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} hr"),
        (hours, minutes) => format!("{hours} hr {minutes} min"),
    }
}

/// Hours and minutes, if the text is about nothing else.
fn parts(text: &str) -> Option<(u32, u32)> {
    let words = |c: char| !c.is_ascii_digit() && !c.is_whitespace() && c != '.' && c != ',';
    let known = |word: &str| ["h", "hr", "hrs", "hour", "hours", "m", "min", "mins", "minute", "minutes"].contains(&word);
    let text = text.trim().to_lowercase();
    if !text.split(|c: char| !words(c)).filter(|word| !word.is_empty()).all(known) {
        return None;
    }
    let minutes = minutes_of(&text);
    (minutes > 0 && minutes < 60 * 100).then_some((minutes / 60, minutes % 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_as_add_ons_write_them() {
        assert_eq!(of_runtime("49 min"), 2_940.0);
        assert_eq!(of_runtime("1h 32min"), 5_520.0);
        assert_eq!(of_runtime("2h"), 7_200.0);
        assert_eq!(of_runtime(""), 0.0);
    }

    #[test]
    fn lengths_as_apple_writes_them() {
        for (text, is, longer) in [
            ("149 min", "2h 29m", "2 hr 29 min"),
            ("1h32min", "1h 32m", "1 hr 32 min"),
            ("2 hr. 5 min.", "2h 5m", "2 hr 5 min"),
            ("120 min", "2h", "2 hr"),
            ("45 min", "45m", "45 min"),
            ("22 Minutes", "22m", "22 min"),
        ] {
            assert_eq!(short(text), is);
            assert_eq!(long(text), longer);
        }
        for text in ["", "45", "3 seasons", "45 min per episode", "~50 min", "0 min"] {
            assert_eq!(short(text), text);
            assert_eq!(long(text), text);
        }
        assert_eq!(in_words(0), "0 min");
    }
}
