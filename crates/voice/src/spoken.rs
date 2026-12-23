//! Turns written text into the way it should be said. The voice already reads
//! ordinary numbers and pounds. This covers what it gets wrong.

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];

/// Names it cannot guess from their spelling.
const NAMES: [(&str, &str); 9] = [
    ("libreoffice", "Leebra Office"),
    ("btinternet", "B T internet"),
    ("btinternet.com", "B T internet dot com"),
    ("safeserf", "Safe Surf"),
    ("pdf", "P D F"),
    ("ok", "okay"),
    ("gp", "G P"),
    ("nhs", "N H S"),
    ("wi-fi", "why fye"),
];

/// Splits text into sentences, each ready to be spoken. Shorter pieces mean the
/// voice starts sooner.
pub fn sentences(text: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut now = String::new();
    let text: Vec<char> = text.chars().filter(|c| !"*#_`•“”\"".contains(*c)).collect();
    for (i, c) in text.iter().enumerate() {
        if *c == '\n' {
            pieces.push(std::mem::take(&mut now));
            continue;
        }
        now.push(*c);
        let ends = ".!?:;…".contains(*c) && text.get(i + 1).is_none_or(|next| next.is_whitespace());
        let title = ["Mr.", "Mrs.", "Ms.", "Dr.", "St."].iter().any(|t| now.ends_with(t));
        if ends && !title && now.len() > 12 {
            pieces.push(std::mem::take(&mut now));
        }
    }
    pieces.push(now);
    pieces.iter().map(|piece| say(piece)).filter(|piece| piece.chars().any(char::is_alphanumeric)).collect()
}

fn say(text: &str) -> String {
    let words: Vec<String> = text.split_whitespace().map(say_word).collect();
    words.join(" ")
}

fn say_word(word: &str) -> String {
    let start = word.len() - word.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '£' && c != '+').len();
    let end = word.trim_end_matches(|c: char| !c.is_alphanumeric()).len();
    if start >= end {
        return word.to_owned();
    }
    let (before, core, after) = (&word[..start], &word[start..end], &word[end..]);
    let lower = core.to_lowercase();
    let changed = NAMES
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|(_, said)| (*said).to_owned())
        .or_else(|| date(core))
        .or_else(|| digits_one_by_one(core))
        .or_else(|| clock(&lower))
        .or_else(|| email_or_site(core));
    format!("{before}{}{after}", changed.unwrap_or_else(|| core.to_owned()))
}

/// 14/03/2027 becomes "14 March 2027", in British order.
fn date(word: &str) -> Option<String> {
    let parts: Vec<&str> = word.split('/').collect();
    let [day, month, year] = parts[..] else { return None };
    let (day, month): (u32, usize) = (day.parse().ok()?, month.parse().ok()?);
    let year: u32 = year.parse().ok()?;
    let year = if year < 100 { year + 2000 } else { year };
    (1..=31).contains(&day).then(|| Some(format!("{day} {} {year}", MONTHS.get(month.checked_sub(1)?)?)))?
}

/// Telephone and account numbers are read a digit at a time.
fn digits_one_by_one(word: &str) -> Option<String> {
    let rest = word.strip_prefix('+').unwrap_or(word);
    let number = rest.len() >= 3 && rest.bytes().all(|b| b.is_ascii_digit());
    if !number || !(rest.starts_with('0') || word.starts_with('+') || rest.len() >= 6) {
        return None;
    }
    let names = ["oh", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
    let said: Vec<&str> = rest.bytes().map(|b| names[usize::from(b - b'0')]).collect();
    Some(if word.starts_with('+') { format!("plus {}", said.join(" ")) } else { said.join(" ") })
}

/// "9am" becomes "9 A M".
fn clock(word: &str) -> Option<String> {
    let (time, half) = word.strip_suffix("am").map(|t| (t, "A M")).or_else(|| word.strip_suffix("pm").map(|t| (t, "P M")))?;
    let fits = !time.is_empty() && time.bytes().all(|b| b.is_ascii_digit() || b == b':' || b == b'.');
    fits.then(|| format!("{} {half}", time.replace('.', ":")))
}

fn email_or_site(word: &str) -> Option<String> {
    let has_dot = word.contains('.') && word.chars().any(char::is_alphabetic) && !word.contains("..");
    if !has_dot || word.len() < 5 {
        return None;
    }
    let word = word.trim_start_matches("https://").trim_start_matches("www.");
    let said = word.replace("btinternet", "B T internet").replace('@', " at ").replace('.', " dot ").replace(['/', '-', '_'], " ");
    Some(said.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_things_become_sayable() {
        let is = |text: &str, said: &str| assert_eq!(sentences(text).join(" | "), said);
        is("See Dr. Patel on 14/03/2027 at 9am.", "See Dr. Patel on 14 March 2027 at 9 A M.");
        is("Call 01483 555123, please.", "Call oh one four eight three five five five one two three, please.");
        is("You spent £42.50. That is all of it.", "You spent £42.50. | That is all of it.");
        is("**Hello** there\n\n- one", "Hello there | - one");
        is("Write to jo@btinternet.com today.", "Write to jo at B T internet dot com today.");
        is("In 2026 I paid £1,250.00.", "In 2026 I paid £1,250.00.");
        is("Is it OK?", "Is it okay?");
        is("...", "");
    }
}
