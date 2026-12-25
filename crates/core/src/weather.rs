//! The forecast, the sun, and the user's own weather journal.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Place {
    pub name: String,
    pub north: f64,
    pub east: f64,
}

/// Larger towns, so that choosing one needs no internet and tells nobody.
const TOWNS: [(&str, f64, f64); 60] = [
    ("Aberdeen", 57.15, -2.09), ("Aberystwyth", 52.42, -4.08), ("Bath", 51.38, -2.36), ("Bedford", 52.14, -0.47), ("Belfast", 54.60, -5.93),
    ("Birmingham", 52.48, -1.90), ("Blackpool", 53.82, -3.05), ("Bournemouth", 50.72, -1.88), ("Bradford", 53.80, -1.75), ("Brighton", 50.82, -0.14),
    ("Bristol", 51.45, -2.59), ("Cambridge", 52.21, 0.12), ("Cardiff", 51.48, -3.18), ("Carlisle", 54.89, -2.93), ("Chester", 53.19, -2.89),
    ("Coventry", 52.41, -1.51), ("Derby", 52.92, -1.48), ("Dover", 51.13, 1.31), ("Dundee", 56.46, -2.97), ("Durham", 54.78, -1.58),
    ("Edinburgh", 55.95, -3.19), ("Exeter", 50.72, -3.53), ("Fort William", 56.82, -5.11), ("Glasgow", 55.86, -4.25), ("Gloucester", 51.86, -2.24),
    ("Hull", 53.74, -0.34), ("Inverness", 57.48, -4.22), ("Ipswich", 52.06, 1.16), ("Kendal", 54.33, -2.75), ("Lancaster", 54.05, -2.80),
    ("Leeds", 53.80, -1.55), ("Leicester", 52.64, -1.13), ("Lincoln", 53.23, -0.54), ("Liverpool", 53.41, -2.98), ("London", 51.51, -0.13),
    ("Londonderry", 55.00, -7.31), ("Manchester", 53.48, -2.24), ("Middlesbrough", 54.57, -1.23), ("Milton Keynes", 52.04, -0.76), ("Newcastle upon Tyne", 54.98, -1.61),
    ("Northampton", 52.24, -0.90), ("Norwich", 52.63, 1.30), ("Nottingham", 52.95, -1.15), ("Oxford", 51.75, -1.26), ("Perth", 56.40, -3.43),
    ("Peterborough", 52.57, -0.24), ("Plymouth", 50.37, -4.14), ("Portsmouth", 50.80, -1.09), ("Preston", 53.76, -2.70), ("Reading", 51.45, -0.97),
    ("Salisbury", 51.07, -1.79), ("Sheffield", 53.38, -1.47), ("Shrewsbury", 52.71, -2.75), ("Southampton", 50.90, -1.40), ("Stoke-on-Trent", 53.00, -2.18),
    ("Swansea", 51.62, -3.94), ("Truro", 50.26, -5.05), ("Worcester", 52.19, -2.22), ("Wrexham", 53.05, -2.99), ("York", 53.96, -1.08),
];

/// Towns that begin like this.
pub fn towns(typed: &str) -> Vec<Place> {
    let found = TOWNS.iter().filter(|(name, ..)| !typed.trim().is_empty() && crate::words::fits(name, typed));
    found.map(|(name, north, east)| Place { name: (*name).into(), north: *north, east: *east }).collect()
}

/// "ls1 4ap" becomes "LS1 4AP". Nothing when it can't be a postcode.
pub fn postcode(typed: &str) -> Option<String> {
    let code: String = typed.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
    if !(5..=7).contains(&code.len()) || !code.is_ascii() {
        return None;
    }
    let (out, end) = code.split_at(code.len() - 3);
    let end = end.as_bytes();
    let good = end[0].is_ascii_digit() && end[1].is_ascii_alphabetic() && end[2].is_ascii_alphabetic();
    let start = out.starts_with(|c: char| c.is_ascii_alphabetic()) && out.contains(|c: char| c.is_ascii_digit()) && out.chars().all(|c| c.is_ascii_alphanumeric());
    (good && start).then(|| format!("{out} {}", &code[code.len() - 3..]))
}

/// How the sky looks, for the little picture.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sky {
    Sun,
    Moon,
    SunAndCloud,
    MoonAndCloud,
    Cloud,
    Fog,
    LightRain,
    HeavyRain,
    Sleet,
    Hail,
    Snow,
    Thunder,
    Unknown,
}

/// The Met Office's numbers for the weather, in a few words.
pub fn sky(code: i64) -> (Sky, &'static str) {
    match code {
        0 => (Sky::Moon, "Clear night"),
        1 => (Sky::Sun, "Sunny"),
        2 => (Sky::MoonAndCloud, "Some cloud"),
        3 => (Sky::SunAndCloud, "Sunny spells"),
        5 => (Sky::Fog, "Mist"),
        6 => (Sky::Fog, "Fog"),
        7 => (Sky::Cloud, "Cloudy"),
        8 => (Sky::Cloud, "Thick cloud"),
        9 | 10 => (Sky::LightRain, "Light showers"),
        11 => (Sky::LightRain, "Drizzle"),
        12 => (Sky::LightRain, "Light rain"),
        13 | 14 => (Sky::HeavyRain, "Heavy showers"),
        15 => (Sky::HeavyRain, "Heavy rain"),
        16 | 17 => (Sky::Sleet, "Sleet showers"),
        18 => (Sky::Sleet, "Sleet"),
        19 | 20 => (Sky::Hail, "Hail showers"),
        21 => (Sky::Hail, "Hail"),
        22 | 23 => (Sky::Snow, "Light snow showers"),
        24 => (Sky::Snow, "Light snow"),
        25 | 26 => (Sky::Snow, "Heavy snow showers"),
        27 => (Sky::Snow, "Heavy snow"),
        28 | 29 => (Sky::Thunder, "Thundery showers"),
        30 => (Sky::Thunder, "Thunder"),
        // The Met Office has no numbers for these, and MET Norway has words.
        101 => (Sky::Sun, "Mostly sunny"),
        102 => (Sky::Moon, "Mostly clear"),
        103 => (Sky::HeavyRain, "Rain"),
        104 => (Sky::HeavyRain, "Showers"),
        105 => (Sky::Snow, "Snow"),
        106 => (Sky::Snow, "Snow showers"),
        _ => (Sky::Unknown, "Not known"),
    }
}

/// Where the wind comes from, from degrees.
pub fn wind_from(degrees: f64) -> &'static str {
    const NAMES: [&str; 8] = ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"];
    NAMES[((degrees.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}

/// Anything the forecasters leave out is left out here, and never made up.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Day {
    pub date: NaiveDate,
    pub code: i64,
    pub night_code: Option<i64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    /// Out of 100.
    pub chance: Option<f64>,
    /// In millimetres, over the whole day.
    pub rain: Option<f64>,
    /// In miles an hour.
    pub wind: Option<f64>,
    pub gust: Option<f64>,
    pub from: Option<f64>,
    pub humidity: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Hour {
    pub time: DateTime<Utc>,
    pub code: i64,
    pub warmth: Option<f64>,
    pub feels: Option<f64>,
    pub chance: Option<f64>,
    pub rain: Option<f64>,
    pub wind: Option<f64>,
}

/// Who made a forecast. Each has to be named wherever it is shown.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Maker {
    /// With the user's own key. All forecasts kept before 0.16 are theirs.
    #[default]
    MetOffice,
    /// The Norwegian Meteorological Institute, which needs no key.
    Norway,
}

impl Maker {
    /// The days are worked out from their hours, so it is "based on" their data.
    pub fn credit(self) -> &'static str {
        match self {
            Self::MetOffice => "Powered by Met Office data",
            Self::Norway => "Based on data from MET Norway (CC BY 4.0)",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::MetOffice => "the Met Office",
            Self::Norway => "MET Norway",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Forecast {
    pub place: Place,
    pub fetched: DateTime<Utc>,
    pub days: Vec<Day>,
    pub hours: Vec<Hour>,
    #[serde(default)]
    pub maker: Maker,
    /// When there may be a newer one, if they said so. They must not be asked before.
    #[serde(default)]
    pub until: Option<DateTime<Utc>>,
    /// Their own words for when this was made, given back to them when asking again.
    #[serde(default)]
    pub made: Option<String>,
}

impl Forecast {
    /// Whether a newer one is worth asking for. The Met Office makes one every hour.
    pub fn is_old(&self, now: DateTime<Utc>) -> bool {
        // A clock that was wrong must not stop the forecast for ever.
        let until = self.until.filter(|until| *until - self.fetched < Duration::hours(12)).unwrap_or(self.fetched + Duration::minutes(60)).max(self.fetched + Duration::minutes(10));
        now > until || self.fetched > now + Duration::minutes(5)
    }

    /// In the evening a new forecast no longer has the morning in it, so what
    /// was expected of today is kept from the one before.
    pub fn keep_today(&mut self, before: &Self, today: NaiveDate) {
        if before.place != self.place || before.maker != self.maker {
            return;
        }
        let Some(old) = before.day(today) else { return };
        let Some(new) = self.days.iter_mut().find(|day| day.date == today) else { return };
        new.high = match (new.high, old.high) {
            (Some(new), Some(old)) => Some(new.max(old)),
            (new, old) => new.or(old),
        };
    }

    pub fn day(&self, date: NaiveDate) -> Option<&Day> {
        self.days.iter().find(|day| day.date == date)
    }

    pub fn now(&self, now: DateTime<Utc>) -> Option<&Hour> {
        self.hours.iter().min_by_key(|hour| (hour.time - now).num_minutes().abs()).filter(|hour| (hour.time - now).num_minutes().abs() <= 90)
    }

    /// The day in one or two sentences, for reading aloud.
    pub fn said(&self, date: NaiveDate) -> Option<String> {
        let day = self.day(date)?;
        let mut said = format!("{}. {}", date.format("%A"), sky(day.code).1);
        if let Some(high) = day.high {
            said += &format!(", up to {high:.0} degrees");
        }
        if let Some(low) = day.low {
            said += &format!(", and down to {low:.0} at night");
        }
        said.push('.');
        if let Some(chance) = day.chance {
            said += &format!(" The chance of rain is {chance:.0} percent.");
        } else if let Some(rain) = day.rain {
            said += &match rain.round() {
                _ if rain < 0.1 => " No rain is expected.".to_owned(),
                0.0 => " Less than a millimetre of rain is expected.".to_owned(),
                1.0 => " About 1 millimetre of rain is expected.".to_owned(),
                whole => format!(" About {whole:.0} millimetres of rain is expected."),
            };
        }
        Some(said)
    }
}

/// When the sun rises and sets, in the time of this computer. Nothing where it
/// does not do both that day. It is right to within a minute or two.
pub fn sun(place: &Place, date: NaiveDate) -> Option<(NaiveTime, NaiveTime)> {
    let (rise, set) = sun_minutes(place, date)?;
    let local = |minutes: f64| {
        let start = date.and_time(NaiveTime::MIN).and_utc();
        Local.from_utc_datetime(&(start + Duration::seconds((minutes * 60.0).round() as i64)).naive_utc()).time()
    };
    Some((local(rise), local(set)))
}

/// From sunrise to sunset, in hours. This is the "real" daylight.
pub fn daylight(place: &Place, date: NaiveDate) -> f64 {
    match sun_minutes(place, date) {
        Some((rise, set)) => (set - rise) / 60.0,
        // Far north, where the sun stays up or stays down.
        None => if (4..=8).contains(&date.month()) == (place.north > 0.0) { 24.0 } else { 0.0 },
    }
}

/// Minutes after midnight in Greenwich, by the usual sums for the sun's place.
fn sun_minutes(place: &Place, date: NaiveDate) -> Option<(f64, f64)> {
    let days = (date - NaiveDate::from_ymd_opt(2000, 1, 1)?).num_days() as f64 - place.east / 360.0;
    let anomaly = (357.5291 + 0.985_600_28 * days).rem_euclid(360.0).to_radians();
    let centre = 1.9148 * anomaly.sin() + 0.02 * (2.0 * anomaly).sin() + 0.0003 * (3.0 * anomaly).sin();
    let along = (anomaly.to_degrees() + centre + 180.0 + 102.9372).rem_euclid(360.0).to_radians();
    // Minutes from noon on the clock to when the sun is highest.
    let noon = 720.0 - 4.0 * place.east + 1440.0 * (0.0053 * anomaly.sin() - 0.0069 * (2.0 * along).sin());
    let tilt = (along.sin() * 23.4393_f64.to_radians().sin()).asin();
    let north = place.north.to_radians();
    let angle = ((-0.833_f64).to_radians().sin() - north.sin() * tilt.sin()) / (north.cos() * tilt.cos());
    if !(-1.0..=1.0).contains(&angle) {
        return None;
    }
    let half = angle.acos().to_degrees() * 4.0;
    Some((noon - half, noon + half))
}

/// "7 h 30" from 7.5.
pub fn hours(hours: f64) -> String {
    let minutes = (hours * 60.0).round() as i64;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes:02}"),
    }
}

/// One day in the journal, as the user saw it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Reading {
    /// In degrees Celsius.
    pub warmth: Option<f64>,
    /// In millimetres.
    pub rain: Option<f64>,
    /// In hours.
    pub daylight: Option<f64>,
    /// Out of 100.
    pub humidity: Option<f64>,
    /// In miles an hour.
    pub wind: Option<f64>,
    pub note: String,
}

impl Reading {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What can be written down about a day.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Warmth,
    Rain,
    Daylight,
    Humidity,
    Wind,
}

impl Kind {
    pub const ALL: [Self; 5] = [Self::Warmth, Self::Rain, Self::Daylight, Self::Humidity, Self::Wind];

    pub fn label(self) -> &'static str {
        match self {
            Self::Warmth => "Temperature, in °C",
            Self::Rain => "Rainfall, in millimetres",
            Self::Daylight => "Daylight, in hours",
            Self::Humidity => "Humidity, out of 100",
            Self::Wind => "Wind speed, in miles an hour",
        }
    }

    pub fn of(self, reading: &Reading) -> Option<f64> {
        match self {
            Self::Warmth => reading.warmth,
            Self::Rain => reading.rain,
            Self::Daylight => reading.daylight,
            Self::Humidity => reading.humidity,
            Self::Wind => reading.wind,
        }
    }

    pub fn set(self, reading: &mut Reading, value: Option<f64>) {
        *match self {
            Self::Warmth => &mut reading.warmth,
            Self::Rain => &mut reading.rain,
            Self::Daylight => &mut reading.daylight,
            Self::Humidity => &mut reading.humidity,
            Self::Wind => &mut reading.wind,
        } = value;
    }

    pub fn shown(self, value: f64) -> String {
        let number = format!("{value:.1}");
        let number = number.strip_suffix(".0").unwrap_or(&number).replace("-0", if value.abs() < 0.05 { "0" } else { "-0" });
        match self {
            Self::Warmth => format!("{number} °C"),
            Self::Rain => format!("{number} mm"),
            Self::Daylight => hours(value),
            Self::Humidity => format!("{number}%"),
            Self::Wind => format!("{number} mph"),
        }
    }

    /// Reads what was typed. Empty is fine and means nothing was written down.
    /// The error says what would be right.
    pub fn read(self, typed: &str) -> Result<Option<f64>, &'static str> {
        let typed = typed.trim().to_lowercase().replace(',', ".").replace(['−', '–'], "-");
        if typed.is_empty() {
            return Ok(None);
        }
        let number = |text: &str| text.trim_matches(|c: char| !c.is_ascii_digit() && c != '-' && c != '.').parse::<f64>().ok();
        let value = if self == Self::Daylight { read_hours(&typed) } else { number(&typed) };
        let (least, most, right) = match self {
            Self::Warmth => (-60.0, 60.0, "The temperature should be a number, such as 12.5."),
            Self::Rain => (0.0, 500.0, "The rainfall should be a number of millimetres, such as 3.2."),
            Self::Daylight => (0.0, 24.0, "Daylight should be hours, such as 7.5 or 7:30."),
            Self::Humidity => (0.0, 100.0, "The humidity should be a number from 0 to 100."),
            Self::Wind => (0.0, 250.0, "The wind speed should be a number of miles an hour, such as 8."),
        };
        value.filter(|value| (least..=most).contains(value)).map(Some).ok_or(right)
    }
}

/// "7:30", "7h 30m", "7 hours 30" and "7.5" are all the same.
fn read_hours(typed: &str) -> Option<f64> {
    let parts: Vec<f64> = typed.split(|c: char| !c.is_ascii_digit() && c != '.').filter(|part| !part.is_empty()).map(str::parse).collect::<Result<_, _>>().ok()?;
    match parts[..] {
        [hours] => Some(hours),
        [hours, minutes] if minutes < 60.0 => Some(hours + minutes / 60.0),
        _ => None,
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Journal(pub BTreeMap<NaiveDate, Reading>);

/// The table for some days, with sums at the end.
pub struct Table {
    pub rows: Vec<(NaiveDate, Reading, f64)>,
}

impl Journal {
    pub fn keep(&mut self, date: NaiveDate, reading: Reading) {
        if reading.is_empty() {
            self.0.remove(&date);
        } else {
            self.0.insert(date, reading);
        }
    }

    pub fn between(&self, from: NaiveDate, to: NaiveDate, place: &Place) -> Table {
        let (from, to) = (from.min(to), from.max(to));
        Table { rows: self.0.range(from..=to).map(|(date, reading)| (*date, reading.clone(), daylight(place, *date))).collect() }
    }
}

impl Table {
    /// The highest, lowest and average of one column, and all of it together.
    pub fn sums(&self, kind: Kind) -> Option<[f64; 4]> {
        let all: Vec<f64> = self.rows.iter().filter_map(|(_, reading, _)| kind.of(reading)).collect();
        if all.is_empty() {
            return None;
        }
        let total: f64 = all.iter().sum();
        Some([all.iter().copied().fold(f64::MIN, f64::max), all.iter().copied().fold(f64::MAX, f64::min), total / all.len() as f64, total])
    }

    pub const HEADS: [&str; 8] = ["Date", "Temperature", "Rainfall", "Recorded daylight", "Real daylight", "Humidity", "Wind speed", "Note"];

    /// Everything as words, for the screen and for paper. The sums come last.
    pub fn cells(&self) -> Vec<[String; 8]> {
        let shown = |kind: Kind, reading: &Reading| kind.of(reading).map_or_else(|| "–".to_owned(), |value| kind.shown(value));
        let mut rows: Vec<[String; 8]> = self
            .rows
            .iter()
            .map(|(date, reading, real)| {
                [
                    date.format("%a %-d %b %Y").to_string(),
                    shown(Kind::Warmth, reading),
                    shown(Kind::Rain, reading),
                    shown(Kind::Daylight, reading),
                    hours(*real),
                    shown(Kind::Humidity, reading),
                    shown(Kind::Wind, reading),
                    reading.note.clone(),
                ]
            })
            .collect();
        if self.rows.len() < 2 {
            return rows;
        }
        let real: Vec<f64> = self.rows.iter().map(|row| row.2).collect();
        let sums = [real.iter().copied().fold(f64::MIN, f64::max), real.iter().copied().fold(f64::MAX, f64::min), real.iter().sum::<f64>() / real.len() as f64];
        for (index, name) in ["Highest", "Lowest", "Average"].into_iter().enumerate() {
            let sum = |kind: Kind| self.sums(kind).map_or_else(|| "–".to_owned(), |sums| kind.shown(sums[index]));
            rows.push([name.into(), sum(Kind::Warmth), sum(Kind::Rain), sum(Kind::Daylight), hours(sums[index]), sum(Kind::Humidity), sum(Kind::Wind), String::new()]);
        }
        if let Some(sums) = self.sums(Kind::Rain) {
            let mut row: [String; 8] = Default::default();
            (row[0], row[2]) = ("Total rain".into(), Kind::Rain.shown(sums[3]));
            rows.push(row);
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leeds() -> Place {
        towns("leeds").remove(0)
    }

    fn day(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, day).unwrap()
    }

    #[test]
    fn a_forecast_is_asked_for_again_only_when_there_may_be_a_newer_one() {
        let now = Utc::now();
        let mut forecast = Forecast { place: towns("Leeds").remove(0), fetched: now, days: Vec::new(), hours: Vec::new(), maker: Maker::Norway, until: Some(now + Duration::minutes(95)), made: None };
        assert!(!forecast.is_old(now + Duration::minutes(90)) && forecast.is_old(now + Duration::minutes(96)));
        // A wrong clock neither asks all the time nor stops asking.
        forecast.until = Some(now - Duration::hours(3));
        assert!(!forecast.is_old(now + Duration::minutes(9)) && forecast.is_old(now + Duration::minutes(11)));
        forecast.until = Some(now + Duration::days(30));
        assert!(forecast.is_old(now + Duration::minutes(61)));
        // One kept by an older Companion has none of this, and is the Met Office's.
        let old: Forecast = serde_json::from_str(r#"{"place":{"name":"Leeds","north":53.8,"east":-1.55},"fetched":"2026-12-24T09:00:00Z","days":[],"hours":[]}"#).unwrap();
        assert_eq!((old.maker, old.until), (Maker::MetOffice, None));
    }

    #[test]
    fn the_sun_rises_and_sets_when_the_almanac_says() {
        // London, midsummer: 4:43 to 21:21 in summer time, which is one hour on.
        let london = towns("London").remove(0);
        let near = |minutes: f64, hour: f64, minute: f64| (minutes - hour * 60.0 - minute).abs() < 3.0;
        let (rise, set) = sun_minutes(&london, day(6, 21)).unwrap();
        assert!(near(rise, 3.0, 43.0) && near(set, 20.0, 21.0), "{rise} {set}");
        // And midwinter: 8:04 to 15:53.
        let (rise, set) = sun_minutes(&london, day(12, 21)).unwrap();
        assert!(near(rise, 8.0, 4.0) && near(set, 15.0, 53.0), "{rise} {set}");
        assert!((daylight(&leeds(), day(3, 20)) - 12.1).abs() < 0.2);
        let far = Place { name: "Far north".into(), north: 75.0, east: 0.0 };
        assert_eq!((daylight(&far, day(6, 21)), daylight(&far, day(12, 21))), (24.0, 0.0));
    }

    #[test]
    fn readings_are_understood_however_they_are_typed() {
        assert_eq!(Kind::Warmth.read(" 12,5 °C"), Ok(Some(12.5)));
        assert_eq!(Kind::Warmth.read("-3"), Ok(Some(-3.0)));
        assert_eq!(Kind::Rain.read(""), Ok(None));
        for typed in ["7:30", "7h 30m", "7 hours 30 minutes", "7.5"] {
            assert_eq!(Kind::Daylight.read(typed), Ok(Some(7.5)), "{typed}");
        }
        assert!(Kind::Daylight.read("25").is_err() && Kind::Humidity.read("120").is_err() && Kind::Wind.read("breezy").is_err());
        assert_eq!([Kind::Warmth.shown(12.0), Kind::Rain.shown(3.25), Kind::Daylight.shown(7.5), Kind::Warmth.shown(-0.01)], ["12 °C", "3.2 mm", "7 h 30", "0 °C"]);
    }

    #[test]
    fn a_table_has_the_days_asked_for_and_the_right_sums() {
        let mut journal = Journal::default();
        for (date, warmth, rain) in [(day(1, 30), 4.0, 2.0), (day(2, 1), 6.0, 0.0), (day(2, 3), 8.0, 5.5)] {
            journal.keep(date, Reading { warmth: Some(warmth), rain: Some(rain), daylight: Some(5.0), ..Reading::default() });
        }
        let table = journal.between(day(2, 28), day(2, 1), &leeds());
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.sums(Kind::Rain), Some([5.5, 0.0, 2.75, 5.5]));
        assert_eq!(table.sums(Kind::Wind), None);
        let cells = table.cells();
        assert_eq!(cells[0][..5], ["Sun 1 Feb 2026", "6 °C", "0 mm", "5 h", "8 h 54"].map(String::from));
        assert_eq!(cells.last().unwrap()[2], "5.5 mm");
        journal.keep(day(2, 1), Reading::default());
        assert_eq!(journal.0.len(), 2);
    }

    #[test]
    fn places_and_postcodes_are_recognised() {
        assert_eq!(postcode("ls14ap").as_deref(), Some("LS1 4AP"));
        assert_eq!(postcode("SW1A 1AA").as_deref(), Some("SW1A 1AA"));
        assert!(postcode("Leeds").is_none() && postcode("12345").is_none() && postcode("LS1 4é").is_none());
        assert_eq!(towns("new")[0].name, "Newcastle upon Tyne");
        assert_eq!([wind_from(0.0), wind_from(200.0), wind_from(350.0)], ["north", "south", "north"]);
    }
}
