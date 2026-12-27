//! How numbers in a spreadsheet are written, and what typed ones mean.

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike};

/// Dates are counted in days from here.
fn start(from_1904: bool) -> NaiveDate {
    if from_1904 { NaiveDate::from_ymd_opt(1904, 1, 1) } else { NaiveDate::from_ymd_opt(1899, 12, 30) }.unwrap_or_default()
}

pub fn moment(number: f64, from_1904: bool) -> Option<NaiveDateTime> {
    if !(0.0..2_958_466.0).contains(&number) {
        return None;
    }
    // Excel believes that there was a 29 February 1900.
    let days = if !from_1904 && number < 60.0 { number.floor() + 1.0 } else { number.floor() };
    let seconds = ((number - number.floor()) * 86_400.0).round() as i64;
    Some(start(from_1904).and_time(NaiveTime::MIN) + TimeDelta::days(days as i64) + TimeDelta::seconds(seconds))
}

pub fn from_date(date: NaiveDate) -> f64 {
    (date - start(false)).num_days() as f64
}

/// The formats that files only give a number for.
pub fn known(id: u32) -> &'static str {
    match id {
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 | 6 => "£#,##0;-£#,##0",
        7 | 8 => "£#,##0.00;-£#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 | 30 => "dd/mm/yyyy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "dd/mm/yyyy h:mm",
        37 | 38 => "#,##0;-#,##0",
        39 | 40 => "#,##0.00;-#,##0.00",
        41 | 42 => "#,##0;-#,##0;-",
        43 | 44 => "#,##0.00;-#,##0.00;-",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => "General",
    }
}

/// The formats that the buttons use.
pub const POUNDS: &str = "\"£\"#,##0.00;[Red]-\"£\"#,##0.00";
pub const PERCENT: &str = "0.##%";
pub const DATE: &str = "dd/mm/yyyy";
pub const TWO_PLACES: &str = "#,##0.00";

pub fn is_date(format: &str) -> bool {
    let mut quoted = false;
    let mut letters = format.split(';').next().unwrap_or_default().chars();
    while let Some(c) = letters.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' | '_' | '*' => {
                letters.next();
            }
            '[' if !quoted => {
                let inside: String = letters.by_ref().take_while(|c| *c != ']').collect();
                if matches!(inside.to_ascii_lowercase().as_str(), "h" | "hh" | "m" | "mm" | "s" | "ss") {
                    return true;
                }
            }
            'd' | 'D' | 'm' | 'M' | 'y' | 'Y' | 'h' | 'H' | 's' | 'S' if !quoted => return true,
            _ => {}
        }
    }
    false
}

/// A plain number as short as it can be, without the small errors of computers.
pub fn plain(number: f64) -> String {
    if number == 0.0 {
        return "0".into();
    }
    let size = number.abs();
    if !(1e-9..1e15).contains(&size) {
        let text = format!("{number:.5e}");
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let digits = if digits.contains('.') { digits.trim_end_matches('0').trim_end_matches('.') } else { digits };
        let power: i32 = power.parse().unwrap_or(0);
        return format!("{digits}E{}{:02}", if power < 0 { '-' } else { '+' }, power.abs());
    }
    let places = (14 - size.log10().floor() as i32).clamp(0, 15) as usize;
    let text = format!("{number:.places$}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" { "0".into() } else { text.into() }
}

/// Shorter still, for a box that is not wide.
fn general(number: f64) -> String {
    let text = plain(number);
    if text.len() <= 11 || text.contains('E') {
        return text;
    }
    let whole = format!("{:.0}", number.trunc()).len();
    let places = 10_usize.saturating_sub(whole);
    let text = format!("{number:.places$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').into() } else { text }
}

/// Writes a number as its format says. The second is whether it is to be red.
pub fn written(number: f64, format: &str, from_1904: bool) -> (String, bool) {
    let parts = sections(format);
    let first = parts[0];
    if first.eq_ignore_ascii_case("general") || first.is_empty() && parts.len() == 1 || first == "@" {
        return (general(number), false);
    }
    // Which part is for this number: more than nothing, less, or nothing.
    let limits: Vec<Option<(String, f64)>> = parts.iter().map(|part| condition(part)).collect();
    let (part, number) = if limits.iter().any(Option::is_some) {
        let fits = |limit: &Option<(String, f64)>| {
            limit.as_ref().is_none_or(|(sign, than)| match sign.as_str() {
                ">" => number > *than,
                ">=" => number >= *than,
                "<" => number < *than,
                "<=" => number <= *than,
                "=" => number == *than,
                _ => number != *than,
            })
        };
        (parts[limits.iter().position(fits).unwrap_or(0)], number)
    } else if number < 0.0 && parts.len() > 1 && !parts[1].is_empty() {
        (parts[1], -number)
    } else if number == 0.0 && parts.len() > 2 {
        (parts[2], number)
    } else {
        (first, number)
    };
    let red = part.to_ascii_lowercase().contains("[red]");
    if part.trim().eq_ignore_ascii_case("general") {
        return (general(number), red);
    }
    let text = if is_date(part) { date(number, part, from_1904).unwrap_or_else(|| general(number)) } else { digits(number, part) };
    (text, red)
}

fn sections(format: &str) -> Vec<&str> {
    let (mut parts, mut from, mut quoted, mut skip) = (Vec::new(), 0, false, false);
    for (at, c) in format.char_indices() {
        if std::mem::take(&mut skip) {
            continue;
        }
        match c {
            '"' => quoted = !quoted,
            '\\' if !quoted => skip = true,
            ';' if !quoted => {
                parts.push(&format[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&format[from..]);
    parts
}

fn condition(part: &str) -> Option<(String, f64)> {
    part.split('[').skip(1).filter_map(|rest| rest.split(']').next()).find_map(|inside| {
        let sign: String = inside.chars().take_while(|c| "<>=".contains(*c)).collect();
        Some((sign.clone(), inside.get(sign.len()..)?.parse().ok()?)).filter(|_| !sign.is_empty())
    })
}

enum Piece {
    Text(String),
    /// 0, # or ?
    Digit(char),
    Point,
    Comma,
    Percent,
    Power(bool),
    Divide,
}

fn pieces(part: &str) -> Vec<Piece> {
    let mut all = Vec::new();
    let mut letters = part.chars().peekable();
    while let Some(c) = letters.next() {
        all.push(match c {
            '"' => Piece::Text(letters.by_ref().take_while(|c| *c != '"').collect()),
            '\\' => Piece::Text(letters.next().map(String::from).unwrap_or_default()),
            '_' => {
                letters.next();
                Piece::Text(" ".into())
            }
            '*' => {
                letters.next();
                continue;
            }
            '[' => {
                // "[$£-809]" is money, and the rest are colours and conditions.
                let inside: String = letters.by_ref().take_while(|c| *c != ']').collect();
                match inside.strip_prefix('$') {
                    Some(money) => Piece::Text(money.split('-').next().unwrap_or_default().into()),
                    None => continue,
                }
            }
            '0' | '#' | '?' => Piece::Digit(c),
            '.' => Piece::Point,
            ',' => Piece::Comma,
            '%' => Piece::Percent,
            '/' => Piece::Divide,
            'E' | 'e' if matches!(letters.peek(), Some('+' | '-')) => Piece::Power(letters.next() == Some('+')),
            '@' => continue,
            c => Piece::Text(c.into()),
        });
    }
    all
}

fn digits(number: f64, part: &str) -> String {
    let all = pieces(part);
    let is_digit = |piece: &Piece| matches!(piece, Piece::Digit(_));
    let Some(first) = all.iter().position(is_digit) else {
        // Only words.
        return all.iter().map(|piece| if let Piece::Text(text) = piece { text.as_str() } else if matches!(piece, Piece::Percent) { "%" } else { "" }).collect();
    };
    let last = all.iter().rposition(is_digit).unwrap_or(first);
    let mut value = number;
    for _ in all.iter().filter(|piece| matches!(piece, Piece::Percent)) {
        value *= 100.0;
    }
    // Commas after the last digit mean thousands.
    let shrinks = all[last + 1..].iter().take_while(|piece| matches!(piece, Piece::Comma)).count();
    value /= 1000_f64.powi(shrinks as i32);
    let around = |piece: &Piece| match piece {
        Piece::Text(text) => text.clone(),
        Piece::Percent => "%".into(),
        Piece::Divide => "/".into(),
        _ => String::new(),
    };
    let sign = if value < 0.0 { "-" } else { "" };
    let before: String = all[..first].iter().map(around).collect();
    let point = all.iter().position(|piece| matches!(piece, Piece::Point));
    let power = all.iter().position(|piece| matches!(piece, Piece::Power(_)));
    if all[first..=last].iter().any(|piece| matches!(piece, Piece::Divide)) {
        let after: String = all[last + 1..].iter().map(around).collect();
        return format!("{sign}{before}{}{after}", fraction(value.abs(), all[first..=last].iter().rev().take_while(|piece| is_digit(piece)).count()));
    }
    let end = power.unwrap_or(last + 1);
    let places = point.map_or(0, |point| all[point..end.max(point)].iter().filter(|piece| is_digit(piece)).count());
    let needed = point.map_or(0, |point| all[point..end.max(point)].iter().filter(|piece| matches!(piece, Piece::Digit('0'))).count());
    let least = all[first..point.unwrap_or(end).max(first)].iter().filter(|piece| matches!(piece, Piece::Digit('0'))).count();
    let grouped = all[first..point.unwrap_or(end).max(first)].iter().any(|piece| matches!(piece, Piece::Comma));
    let mut size = value.abs();
    let mut after_power = String::new();
    if let Some(at) = power {
        let mut ten = if size == 0.0 { 0 } else { size.log10().floor() as i32 };
        size /= 10_f64.powi(ten);
        if format!("{size:.places$}").starts_with("10") {
            size /= 10.0;
            ten += 1;
        }
        let wide = all[at..].iter().filter(|piece| is_digit(piece)).count();
        let plus = matches!(all[at], Piece::Power(true));
        after_power = format!("E{}{:0wide$}", if ten < 0 { "-" } else if plus { "+" } else { "" }, ten.abs());
    }
    // A little more, so that 1.005 is not written as 1.00.
    let text = format!("{:.places$}", size + size * 1e-15);
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut whole = if whole == "0" && least == 0 && places > 0 { String::new() } else { format!("{whole:0>least$}") };
    if whole == "0" && least == 0 {
        whole.clear();
    }
    if grouped {
        let digits: Vec<char> = whole.chars().collect();
        whole = digits.iter().enumerate().flat_map(|(at, c)| (at > 0 && (digits.len() - at).is_multiple_of(3)).then_some(',').into_iter().chain([*c])).collect();
    }
    let mut part = part.to_owned();
    while part.len() > needed && part.ends_with('0') {
        part.pop();
    }
    let dot = if point.is_some() && (!part.is_empty() || needed > 0) { "." } else { "" };
    // Telephone numbers and the like have other things between the digits.
    let after: String = all[last + 1..].iter().map(around).collect();
    let between = all[first..end.min(last + 1)].iter().any(|piece| matches!(piece, Piece::Text(_)));
    if between && point.is_none() && power.is_none() {
        let mut digits: Vec<char> = whole.chars().filter(|c| *c != ',').collect();
        let mut out = Vec::new();
        for piece in all[first..=last].iter().rev() {
            match piece {
                Piece::Digit(kind) => out.push(digits.pop().map(String::from).unwrap_or_else(|| if *kind == '0' { "0".into() } else { String::new() })),
                piece => out.push(around(piece)),
            }
        }
        out.extend(digits.iter().rev().map(|c| c.to_string()));
        out.reverse();
        return format!("{sign}{before}{}{after}", out.concat());
    }
    let sign = if whole.chars().chain(part.chars()).any(|c| c.is_ascii_digit() && c != '0') || !after_power.is_empty() { sign } else { "" };
    format!("{sign}{before}{whole}{dot}{part}{after_power}{after}")
}

fn fraction(number: f64, digits: usize) -> String {
    let most = 10_u32.pow(digits.clamp(1, 3) as u32) - 1;
    let whole = number.floor();
    let rest = number - whole;
    let (top, bottom) = (1..=most).map(|bottom| ((rest * f64::from(bottom)).round(), bottom)).min_by(|a, b| (rest - a.0 / f64::from(a.1)).abs().total_cmp(&(rest - b.0 / f64::from(b.1)).abs())).unwrap_or((0.0, 1));
    match (whole, top) {
        (whole, 0.0) => format!("{whole:.0}"),
        (whole, top) if top == f64::from(bottom) => format!("{:.0}", whole + 1.0),
        (0.0, top) => format!("{top:.0}/{bottom}"),
        (whole, top) => format!("{whole:.0} {top:.0}/{bottom}"),
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

fn date(number: f64, part: &str, from_1904: bool) -> Option<String> {
    let when = moment(number, from_1904)?;
    let lower = part.to_ascii_lowercase();
    let halves = lower.contains("am/pm") || lower.contains("a/p");
    let letters: Vec<char> = part.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    let mut after_hour = false;
    while at < letters.len() {
        let c = letters[at].to_ascii_lowercase();
        let run = letters[at..].iter().take_while(|other| other.to_ascii_lowercase() == c).count();
        let rest: String = letters[at..].iter().take(5).collect::<String>().to_ascii_lowercase();
        if rest == "am/pm" {
            out.push_str(if when.hour() < 12 { "am" } else { "pm" });
            at += 5;
            continue;
        }
        if rest.starts_with("a/p") {
            out.push(if when.hour() < 12 { 'a' } else { 'p' });
            at += 3;
            continue;
        }
        match c {
            'd' => out.push_str(&match run {
                1 => when.day().to_string(),
                2 => format!("{:02}", when.day()),
                run => {
                    let name = DAYS[when.weekday().num_days_from_monday() as usize];
                    if run == 3 { name[..3].into() } else { name.into() }
                }
            }),
            'm' => {
                let next = letters[at + run..].iter().find(|c| c.is_ascii_alphabetic());
                if after_hour || next.is_some_and(|c| c.eq_ignore_ascii_case(&'s')) {
                    out.push_str(&if run == 1 { when.minute().to_string() } else { format!("{:02}", when.minute()) });
                } else {
                    let name = MONTHS[when.month0() as usize];
                    out.push_str(&match run {
                        1 => when.month().to_string(),
                        2 => format!("{:02}", when.month()),
                        3 => name[..3].into(),
                        5 => name[..1].into(),
                        _ => name.into(),
                    });
                }
            }
            'y' => out.push_str(&if run <= 2 { format!("{:02}", when.year() % 100) } else { when.year().to_string() }),
            'h' => {
                let hour = if halves { (when.hour() + 11) % 12 + 1 } else { when.hour() };
                out.push_str(&if run == 1 { hour.to_string() } else { format!("{hour:02}") });
            }
            's' => out.push_str(&if run == 1 { when.second().to_string() } else { format!("{:02}", when.second()) }),
            '[' => {
                let end = letters[at..].iter().position(|c| *c == ']').unwrap_or(0);
                let inside: String = letters[at + 1..at + end.max(1)].iter().collect::<String>().to_ascii_lowercase();
                match inside.chars().next() {
                    Some('h') => {
                        out.push_str(&format!("{:.0}", (number * 24.0 + 1e-6).floor()));
                        after_hour = true;
                    }
                    Some('m') if inside.chars().all(|c| c == 'm') => out.push_str(&format!("{:.0}", (number * 1440.0 + 1e-6).floor())),
                    Some('s') if inside.chars().all(|c| c == 's') => out.push_str(&format!("{:.0}", number * 86400.0)),
                    _ => {}
                }
                at += end.max(1) + 1;
                continue;
            }
            '"' => {
                let end = letters[at + 1..].iter().position(|c| *c == '"').unwrap_or(0);
                out.extend(&letters[at + 1..at + 1 + end]);
                at += end + 2;
                continue;
            }
            '\\' | '_' => {
                out.extend(letters.get(at + 1).filter(|_| c == '\\'));
                at += 2;
                continue;
            }
            '*' => {
                at += 2;
                continue;
            }
            '@' => {}
            c => {
                out.extend(std::iter::repeat_n(c, run));
            }
        }
        if c.is_ascii_alphabetic() {
            after_hour = c == 'h';
        }
        at += run;
    }
    Some(out.trim().to_owned())
}

/// What somebody means who types this in a box: a number, and the format it
/// should be shown in if it is not the usual one.
pub fn meant(text: &str) -> Option<(f64, Option<&'static str>)> {
    let text = text.trim();
    // A telephone number, which must keep the nought it starts with.
    if text.len() > 1 && text.starts_with('0') && text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if let Some(number) = number(text) {
        return Some((number, None));
    }
    // "-£5" as well as "£-5".
    let (sign, rest) = text.strip_prefix('-').map_or((1.0, text), |rest| (-1.0, rest));
    if let Some(money) = rest.strip_prefix('£') {
        return number(money).map(|number| (number * sign, Some(POUNDS)));
    }
    if let Some(part) = text.strip_suffix('%') {
        return number(part).map(|number| (number / 100.0, Some(PERCENT)));
    }
    if let Some((hours, minutes)) = text.split_once(':') {
        let (hours, minutes): (f64, f64) = (hours.parse().ok()?, minutes.parse().ok()?);
        return ((0.0..24.0).contains(&hours) && (0.0..60.0).contains(&minutes)).then_some(((hours * 60.0 + minutes) / 1440.0, Some("hh:mm")));
    }
    read_date(text).map(|date| (from_date(date), Some(DATE)))
}

pub fn number(text: &str) -> Option<f64> {
    let text = text.trim();
    let whole = text.strip_prefix(['-', '+']).unwrap_or(text);
    if !whole.starts_with(|c: char| c.is_ascii_digit() || c == '.') || !whole.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    // Only where commas belong, so that "1,2" stays as it was typed.
    if whole.contains(',') {
        let before = whole.split('.').next()?;
        let groups: Vec<&str> = before.split(',').collect();
        if groups[0].is_empty() || groups[0].len() > 3 || groups[1..].iter().any(|group| group.len() != 3) || whole[before.len()..].contains(',') {
            return None;
        }
    }
    text.replace(',', "").parse().ok().filter(|number: &f64| number.is_finite())
}

/// "3/4/2026", "3 April 2026" or "3 Apr".
pub fn read_date(text: &str) -> Option<NaiveDate> {
    let parts: Vec<&str> = text.split(['/', '-', ' ', '.']).filter(|part| !part.is_empty()).collect();
    let [day, month, rest @ ..] = parts.as_slice() else { return None };
    if rest.len() > 1 {
        return None;
    }
    let is_iso = day.len() == 4 && rest.len() == 1;
    let year = |text: &str| text.parse::<i32>().ok().filter(|_| matches!(text.len(), 2 | 4)).map(|year| if text.len() == 2 { year + if year < 50 { 2000 } else { 1900 } } else { year });
    if is_iso {
        return NaiveDate::from_ymd_opt(day.parse().ok()?, month.parse().ok()?, rest[0].parse().ok()?);
    }
    let named = MONTHS.iter().position(|name| month.len() >= 3 && name.to_lowercase().starts_with(&month.to_lowercase())).map(|at| at as u32 + 1);
    // "1/2" by itself could be a half.
    if named.is_none() && rest.is_empty() {
        return None;
    }
    let month = named.or_else(|| month.parse().ok())?;
    let day = day.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok()?;
    let year = match rest {
        [text] => year(text)?,
        _ => chrono::Local::now().year(),
    };
    NaiveDate::from_ymd_opt(year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(number: f64, format: &str) -> String {
        written(number, format, false).0
    }

    #[test]
    fn numbers_are_written_as_their_format_says() {
        assert_eq!(shown(1234.5, POUNDS), "£1,234.50");
        assert_eq!(written(-3.0, POUNDS, false), ("-£3.00".into(), true));
        assert_eq!(shown(0.175, PERCENT), "17.5%");
        assert_eq!(shown(0.5, "0%"), "50%");
        assert_eq!(shown(1234567.0, "#,##0"), "1,234,567");
        assert_eq!(shown(0.0, "#,##0.00;-#,##0.00;-"), "-");
        assert_eq!(shown(5.0, "000"), "005");
        assert_eq!(shown(1.5, "# ?/?"), "1 1/2");
        assert_eq!(shown(12345.0, "0.00E+00"), "1.23E+04");
        assert_eq!(shown(1603123456.0, "00000 000000"), "01603 123456");
        assert_eq!(shown(1234.5, "[$£-809]#,##0.00"), "£1,234.50");
        assert_eq!(shown(-0.001, "0.00"), "0.00");
        assert_eq!(shown(3.0, "0 \"eggs\""), "3 eggs");
    }

    #[test]
    fn plain_numbers_have_no_small_errors() {
        assert_eq!((plain(0.1 + 0.2), plain(111.5), plain(-2.0), plain(1e20)), ("0.3".into(), "111.5".into(), "-2".into(), "1E+20".into()));
        assert_eq!(shown(1.0 / 3.0, "General"), "0.333333333");
    }

    #[test]
    fn dates_and_times() {
        let day = from_date(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap());
        assert_eq!(day, 46383.0);
        assert_eq!(shown(day, "dd/mm/yyyy"), "27/12/2026");
        assert_eq!(shown(day, "dddd d mmmm yyyy"), "Sunday 27 December 2026");
        assert_eq!(shown(day + 0.6, "h:mm AM/PM"), "2:24 pm");
        assert_eq!(shown(1.5, "[h]:mm"), "36:00");
    }

    #[test]
    fn what_is_typed_is_understood() {
        assert_eq!(meant("1,234.50"), Some((1234.5, None)));
        assert_eq!(meant("£40"), Some((40.0, Some(POUNDS))));
        assert_eq!(meant("-£4.20").unwrap().0, -4.2);
        assert_eq!(meant("5%"), Some((0.05, Some(PERCENT))));
        assert_eq!(meant("27/12/2026"), Some((46383.0, Some(DATE))));
        assert_eq!(meant("27 Dec 2026").unwrap().0, 46383.0);
        for words in ["Gas", "1,2", "1/2", "10 High Street", "01603 123456", "01603123456", "", "-", "inf"] {
            assert_eq!(meant(words), None, "{words}");
        }
    }
}
