//! The forecast from the Norwegian Meteorological Institute, which covers the
//! whole world and needs no key. Their rules are at
//! <https://api.met.no/doc/TermsOfService>: say who is asking and how to reach
//! them, never ask again before the time they give, and name them beside the
//! forecast.

use companion_core::log;
use crate::{NO_ANSWER, Trouble, agent, body};
use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone, Timelike, Utc};
use companion_core::weather::{Day, Forecast, Hour, Maker, Place};
use serde_json::Value;

const SERVICE: &str = "https://api.met.no/weatherapi/locationforecast/2.0/complete";
/// Where their data and its rules can be read about.
pub const ABOUT: &str = "https://api.met.no/doc/License";

/// An email address or website where the makers of Companion can be reached. It is
/// sent with every request, because MET Norway blocks programs that leave it out.
/// It is given when the program is built, and is never the user's own address.
const CONTACT: Option<&str> = option_env!("COMPANION_CONTACT");

/// They asked us to stop, so they are left alone for much longer.
pub const REFUSED: Trouble = "The free forecast is not available at the moment. I will try again later.";
const STRANGE: Trouble = "MET Norway sent something I can't read. I will try again later.";

const MILES: f64 = 2.236_936;

/// The forecast before this one is given back when nothing has changed since.
pub fn forecast(place: &Place, before: Option<&Forecast>) -> Result<Forecast, Trouble> {
    let contact = CONTACT.map(str::trim).filter(|contact| !contact.is_empty()).ok_or("The free forecast is not switched on in this copy of Companion.")?;
    // Even when somebody presses something, they are not asked too soon.
    if let Some(before) = before.filter(|before| before.maker == Maker::Norway && before.place == *place && !before.is_old(Utc::now())) {
        return Ok(before.clone());
    }
    forecast_from(SERVICE, contact, place, before)
}

fn forecast_from(service: &str, contact: &str, place: &Place, before: Option<&Forecast>) -> Result<Forecast, Trouble> {
    let before = before.filter(|before| before.maker == Maker::Norway && before.place == *place);
    let name = format!("CompanionDesktop/{} {contact}", env!("CARGO_PKG_VERSION"));
    // To about a kilometre, which is as fine as a forecast is.
    let request = agent(0).get(service).header("user-agent", name).header("accept", "application/json");
    let mut request = request.query("lat", format!("{:.2}", place.north)).query("lon", format!("{:.2}", place.east));
    if let Some(made) = before.and_then(|before| before.made.as_deref()) {
        request = request.header("if-modified-since", made);
    }
    let answer = request.call().inspect_err(log::because("asking MET Norway")).map_err(|_| NO_ANSWER)?;
    let header = |name: &str| answer.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_owned);
    let until = header("expires").and_then(|text| DateTime::parse_from_rfc2822(&text).ok()).map(|time| time.to_utc());
    let made = header("last-modified");
    let now = Utc::now();
    let mut forecast = match (answer.status().as_u16(), before) {
        // 203 means that this address will be replaced one day.
        (200 | 203, _) => {
            let answer = serde_json::from_str(&body(answer)?).inspect_err(log::because("understanding MET Norway")).map_err(|_| STRANGE)?;
            let mut forecast = read(place, &answer, &Local, now).ok_or(STRANGE)?;
            if let Some(before) = before {
                forecast.keep_today(before, Local::now().date_naive());
            }
            Forecast { made, ..forecast }
        }
        (304, Some(before)) => before.clone(),
        (403 | 429, _) => return Err(REFUSED),
        _ => return Err("MET Norway is not answering at the moment. I will try again later."),
    };
    forecast.fetched = now;
    forecast.until = until;
    Ok(forecast)
}

/// One of their times, with what it says about the hours after it.
struct Entry<'a> {
    time: DateTime<Utc>,
    data: &'a Value,
}

impl Entry<'_> {
    fn at(&self, name: &str, least: f64, most: f64) -> Option<f64> {
        number(&self.data["instant"]["details"][name], least, most)
    }

    fn over(&self, period: &str, name: &str, least: f64, most: f64) -> Option<f64> {
        number(&self.data[period]["details"][name], least, most)
    }

    fn symbol(&self, period: &str) -> Option<&str> {
        self.data[period]["summary"]["symbol_code"].as_str()
    }

    /// The shortest time it speaks for: one hour at first, and six later on.
    fn period(&self) -> Option<(&'static str, Duration)> {
        let hours = [("next_1_hours", 1), ("next_6_hours", 6)];
        hours.into_iter().find(|(name, _)| self.data[*name]["details"]["precipitation_amount"].is_number()).map(|(name, hours)| (name, Duration::hours(hours)))
    }
}

fn number(value: &Value, least: f64, most: f64) -> Option<f64> {
    value.as_f64().filter(|value| (least..=most).contains(value))
}

/// The clock is given, so that a test is the same everywhere.
fn read<Z: TimeZone>(place: &Place, answer: &Value, clock: &Z, now: DateTime<Utc>) -> Option<Forecast> {
    let list = answer.pointer("/properties/timeseries")?.as_array()?;
    let mut entries: Vec<Entry> = list.iter().take(400).filter_map(|entry| Some(Entry { time: DateTime::parse_from_rfc3339(entry["time"].as_str()?).ok()?.to_utc(), data: &entry["data"] })).collect();
    entries.sort_by_key(|entry| entry.time);
    let hours = entries
        .iter()
        .filter(|entry| entry.data["next_1_hours"].is_object())
        .map(|entry| Hour {
            time: entry.time,
            code: entry.symbol("next_1_hours").map_or(-1, |symbol| code(symbol, symbol.ends_with("_night"))),
            warmth: entry.at("air_temperature", -90.0, 70.0),
            feels: entry.at("apparent_air_temperature", -110.0, 80.0),
            // Only given near Norway. It is left out elsewhere, and not made up.
            chance: entry.over("next_1_hours", "probability_of_precipitation", 0.0, 100.0),
            rain: entry.over("next_1_hours", "precipitation_amount", 0.0, 1000.0),
            wind: entry.at("wind_speed", 0.0, 150.0).map(|speed| speed * MILES),
        })
        .collect();
    let mut dates: Vec<NaiveDate> = entries.iter().map(|entry| entry.time.with_timezone(clock).date_naive()).collect();
    dates.dedup();
    let today = now.with_timezone(clock).date_naive();
    let days: Vec<Day> = dates.into_iter().filter(|date| *date >= today).filter_map(|date| day(&entries, date, date == today, clock)).collect();
    (!days.is_empty()).then(|| Forecast { place: place.clone(), fetched: now, days, hours, maker: Maker::Norway, until: None, made: None })
}

/// They speak of hours, and people think in days. Nothing when too little of the
/// day is known, as at the far end of the forecast.
fn day<Z: TimeZone>(entries: &[Entry], date: NaiveDate, is_today: bool, clock: &Z) -> Option<Day> {
    // Hours after the midnight that this day begins with, on the user's clock.
    let hour = |time: DateTime<Utc>| {
        let local = time.with_timezone(clock);
        (local.date_naive() - date).num_days() * 24 + i64::from(local.hour())
    };
    let within = |from: i64, to: i64| entries.iter().filter(move |entry| (from..to).contains(&hour(entry.time)));
    // Each stretch of time once, although the six hours overlap the single ones.
    let mut stretches = Vec::new();
    let mut end = DateTime::<Utc>::MIN_UTC;
    for entry in entries {
        if let Some((name, long)) = entry.period().filter(|_| entry.time >= end) {
            end = entry.time + long;
            stretches.push((entry, name, long, hour(entry.time + long / 2)));
        }
    }
    let part = |from: i64, to: i64| stretches.iter().filter(move |stretch| (from..to).contains(&stretch.3));
    // The temperatures at their times, and the most or least of each six hours.
    let warmths = |from: i64, to: i64, name: &'static str| {
        let six = part(from, to).filter_map(move |(entry, period, ..)| entry.over(period, name, -90.0, 70.0));
        within(from, to).filter_map(|entry| entry.at("air_temperature", -90.0, 70.0)).chain(six).collect::<Vec<f64>>()
    };
    let known: i64 = part(0, 24).map(|stretch| stretch.2.num_hours()).sum();
    if known < 18 && !is_today {
        return None;
    }
    // Late in the day the warmest hours are over, and what is left is not the highest.
    let first = within(0, 24).map(|entry| hour(entry.time)).min().unwrap_or(24);
    let high = if first <= 15 { warmths(0, 24, "air_temperature_max").into_iter().reduce(f64::max) } else { None };
    // The night that follows, as it is said on the television.
    let low = warmths(21, 33, "air_temperature_min").into_iter().reduce(f64::min);
    let half = |from: i64, to: i64| within(from, to).find_map(|entry| entry.symbol("next_12_hours").or_else(|| entry.symbol("next_6_hours")));
    // From about seven to seven. Later on, what is left of today.
    let light = half(6, 9).or_else(|| within(0, 24).find_map(|entry| entry.symbol("next_6_hours").or_else(|| entry.symbol("next_1_hours"))));
    let over = |from: i64, to: i64| within(from, to).find_map(|entry| entry.over("next_12_hours", "probability_of_precipitation", 0.0, 100.0));
    let sixes = || within(if is_today { 0 } else { 6 }, 18).filter_map(|entry| entry.over("next_6_hours", "probability_of_precipitation", 0.0, 100.0)).reduce(f64::max);
    let midday = within(0, 24).min_by_key(|entry| (hour(entry.time) - 12).abs());
    let noon = |name: &str, most: f64| midday.and_then(|entry| entry.at(name, 0.0, most));
    Some(Day {
        date,
        code: light.map_or(-1, |symbol| code(symbol, is_today && first >= 18)),
        night_code: half(18, 21).map(|symbol| code(symbol, true)),
        high,
        low,
        chance: over(6, 9).or_else(sixes),
        // Part of a day's rain would look like a dry day.
        rain: part(0, 24).filter(|_| known >= 23 || is_today).map(|(entry, period, ..)| entry.over(period, "precipitation_amount", 0.0, 1000.0)).reduce(|all, one| Some(all? + one?)).flatten(),
        wind: noon("wind_speed", 150.0).map(|speed| speed * MILES),
        gust: noon("wind_speed_of_gust", 200.0).map(|speed| speed * MILES),
        from: noon("wind_from_direction", 360.0),
        humidity: noon("relative_humidity", 100.0),
    })
}

/// Their word for the weather, such as "lightrainshowers_day", as a number that
/// `companion_core::weather::sky` knows.
fn code(symbol: &str, night: bool) -> i64 {
    let word = symbol.split('_').next().unwrap_or_default();
    let by_day = |day: i64, at_night: i64| if night { at_night } else { day };
    let (light, heavy) = (word.starts_with("light"), word.starts_with("heavy"));
    let showers = word.contains("showers");
    let one_of = |least: i64, middle: i64, most: i64| if light { least } else if heavy { most } else { middle };
    match word {
        "clearsky" => by_day(1, 0),
        "fair" => by_day(101, 102),
        "partlycloudy" => by_day(3, 2),
        "cloudy" => 7,
        "fog" => 6,
        _ if word.ends_with("thunder") => if showers { by_day(29, 28) } else { 30 },
        _ if word.contains("sleet") => if showers { by_day(17, 16) } else { 18 },
        _ if word.contains("snow") => if showers { one_of(by_day(23, 22), 106, by_day(26, 25)) } else { one_of(24, 105, 27) },
        _ if word.contains("rain") => if showers { one_of(by_day(10, 9), 104, by_day(14, 13)) } else { one_of(12, 103, 15) },
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use companion_core::weather::{Sky, sky};
    use serde_json::json;
    use std::io::{Read as _, Write as _};

    fn leeds() -> Place {
        Place { name: "Leeds".into(), north: 53.7997, east: -1.5492 }
    }

    fn start() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 10, 5, 0, 0).unwrap()
    }

    /// Hourly for two and a half days and then every six hours, as theirs are.
    fn answer(start: DateTime<Utc>) -> Value {
        let begin = start.date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc();
        let singles = (start - begin).num_hours()..60;
        let entry = |ahead: i64, single: bool| {
            let time = begin + Duration::hours(ahead);
            let warmth = 4.0 + if time.hour() == 14 { 5.0 } else { 0.0 } - if time.hour() == 3 { 6.0 } else { 0.0 };
            let mut data = json!({ "instant": { "details": { "air_temperature": warmth, "apparent_air_temperature": warmth - 3.0, "wind_speed": 10.0, "wind_speed_of_gust": 20.0, "wind_from_direction": 225.0, "relative_humidity": 80.0 } } });
            if single {
                data["next_1_hours"] = json!({ "summary": { "symbol_code": "lightrain" }, "details": { "precipitation_amount": 0.5 } });
            }
            if ahead < 234 {
                data["next_6_hours"] = json!({ "summary": { "symbol_code": "rain" }, "details": { "precipitation_amount": 3.0, "air_temperature_max": warmth + 1.0, "air_temperature_min": warmth - 1.0, "probability_of_precipitation": 60.0 } });
            }
            if ahead < 228 {
                data["next_12_hours"] = json!({ "summary": { "symbol_code": "partlycloudy_night" }, "details": { "probability_of_precipitation": 70.0 } });
            }
            json!({ "time": time.format("%Y-%m-%dT%H:%M:%SZ").to_string(), "data": data })
        };
        let list: Vec<Value> = singles.map(|ahead| entry(ahead, true)).chain((60..=234).step_by(6).map(|ahead| entry(ahead, false))).collect();
        json!({ "type": "Feature", "properties": { "timeseries": list } })
    }

    #[test]
    fn hours_become_days() {
        let forecast = read(&leeds(), &answer(start()), &Utc, start()).unwrap();
        assert_eq!(forecast.maker, Maker::Norway);
        assert_eq!((forecast.hours.len(), forecast.hours[0].feels), (55, Some(1.0)));
        assert!(forecast.now(start()).is_some());
        // The tenth day has only eighteen hours, too few to add up its rain.
        assert_eq!((forecast.days.len(), forecast.days[9].rain, forecast.days[9].high), (10, None, Some(5.0)));
        let tomorrow = &forecast.days[1];
        // The night's coldest hour is after midnight.
        assert_eq!((tomorrow.high, tomorrow.low, tomorrow.chance, tomorrow.rain), (Some(9.0), Some(-2.0), Some(70.0), Some(12.0)));
        // A sun by day and a moon by night, whatever their dark winter mornings say.
        assert_eq!((tomorrow.code, tomorrow.night_code), (3, Some(2)));
        assert!((tomorrow.wind.unwrap() - 22.4).abs() < 0.1 && (tomorrow.gust.unwrap() - 44.7).abs() < 0.1);
        assert_eq!((tomorrow.from, tomorrow.humidity), (Some(225.0), Some(80.0)));
        // Where the single hours end, no rain is counted twice.
        assert!(forecast.days[1..9].iter().all(|day| day.rain == Some(12.0)), "{:?}", forecast.days);
        assert_eq!(forecast.days[4].high, Some(5.0));
        assert_eq!(forecast.said(tomorrow.date).unwrap(), "Sunday. Sunny spells, up to 9 degrees, and down to -2 at night. The chance of rain is 70 percent.");
    }

    #[test]
    fn days_are_those_of_the_users_clock() {
        let summer = chrono::FixedOffset::east_opt(3600).unwrap();
        let forecast = read(&leeds(), &answer(start()), &summer, start()).unwrap();
        // Their six hours do not begin at midnight there, so one hour may fall on either side.
        assert!(forecast.days[1..9].iter().all(|day| (11.5..=12.5).contains(&day.rain.unwrap())), "{:?}", forecast.days);
        // Half past eleven at night in Greenwich is already tomorrow.
        let late = start() + Duration::minutes(18 * 60 + 30);
        assert_eq!(read(&leeds(), &answer(start()), &summer, late).unwrap().days[0].date.to_string(), "2026-01-11");
    }

    #[test]
    fn an_evening_keeps_what_the_day_was() {
        let evening = start() + Duration::hours(14);
        let mut late = read(&leeds(), &answer(evening), &Utc, evening).unwrap();
        assert_eq!((late.days[0].high, late.days[0].low, late.days[0].rain), (None, Some(-2.0), Some(2.5)));
        assert_eq!(sky(late.days[0].code).0, Sky::HeavyRain);
        let early = read(&leeds(), &answer(start()), &Utc, start()).unwrap();
        late.keep_today(&early, start().date_naive());
        assert_eq!(late.days[0].high, Some(9.0));
        let elsewhere = Forecast { place: Place { name: "York".into(), ..leeds() }, ..early };
        let mut other = read(&leeds(), &answer(evening), &Utc, evening).unwrap();
        other.keep_today(&elsewhere, start().date_naive());
        assert_eq!(other.days[0].high, None);
    }

    #[test]
    fn what_is_missing_or_strange_is_left_out() {
        let mut answer = answer(start());
        for entry in answer["properties"]["timeseries"].as_array_mut().unwrap() {
            entry["data"]["instant"]["details"] = json!({ "air_temperature": 900.0 });
            for period in ["next_6_hours", "next_12_hours"] {
                entry["data"][period] = Value::Null;
            }
        }
        let forecast = read(&leeds(), &answer, &Utc, start()).unwrap();
        let day = &forecast.days[1];
        assert_eq!((day.high, day.low, day.wind, day.chance, day.rain), (None, None, None, None, Some(12.0)));
        for strange in [json!({}), json!([]), json!({ "properties": { "timeseries": [{ "time": "now" }] } })] {
            assert!(read(&leeds(), &strange, &Utc, start()).is_none());
        }
    }

    /// The names and gaps are those of a real answer for Leeds, on 25 December 2026.
    #[test]
    fn a_british_forecast_has_no_chance_of_rain_or_gusts() {
        let details = |warmth: f64| json!({ "air_pressure_at_sea_level": 1020.0, "air_temperature": warmth, "apparent_air_temperature": 11.7, "cloud_area_fraction": 99.2, "relative_humidity": 80.8, "wind_from_direction": 219.9, "wind_speed": 4.9 });
        let entry = |hour: u32| json!({ "time": format!("2026-12-25T{hour:02}:00:00Z"), "data": {
            "instant": { "details": details(13.2) },
            "next_1_hours": { "summary": { "symbol_code": "cloudy" }, "details": { "precipitation_amount": 0.1 } },
            "next_6_hours": { "summary": { "symbol_code": "cloudy" }, "details": { "air_temperature_max": 13.2, "air_temperature_min": 12.4, "precipitation_amount": 0.6 } },
            "next_12_hours": { "summary": { "symbol_code": "lightrain" }, "details": {} },
        } });
        let answer = json!({ "properties": { "timeseries": (13..24).map(entry).collect::<Vec<_>>() } });
        let forecast = read(&leeds(), &answer, &Utc, Utc.with_ymd_and_hms(2026, 12, 25, 13, 5, 0).unwrap()).unwrap();
        let day = &forecast.days[0];
        assert_eq!((day.chance, day.gust, day.high, day.low, day.code), (None, None, Some(13.2), Some(13.2), 7));
        assert_eq!(forecast.hours[0].feels, Some(11.7));
        assert_eq!(forecast.said(day.date).unwrap(), "Friday. Cloudy, up to 13 degrees, and down to 13 at night. About 1 millimetre of rain is expected.");
    }

    #[test]
    fn every_word_of_theirs_is_known() {
        let mut words: Vec<String> = ["clearsky", "fair", "partlycloudy", "cloudy", "fog"].map(String::from).to_vec();
        for much in ["light", "", "heavy"] {
            for what in ["rain", "sleet", "snow"] {
                for how in ["", "showers"] {
                    words.extend(["", "andthunder"].map(|end| format!("{much}{what}{how}{end}")));
                }
            }
        }
        // Two of theirs are spelled like this.
        words.extend(["lightssleetshowersandthunder".into(), "lightssnowshowersandthunder".into()]);
        for word in words {
            for night in [false, true] {
                assert_ne!(sky(code(&format!("{word}_day"), night)).0, Sky::Unknown, "{word}");
            }
        }
        assert_eq!(sky(code("clearsky_night", true)), (Sky::Moon, "Clear night"));
        assert_eq!(sky(code("heavyrain", false)).1, "Heavy rain");
        assert_eq!(sky(code("lightsnowshowers_day", false)).1, "Light snow showers");
        assert_eq!(code("raining cats", true), 103);
        assert_eq!(code("", true), -1);
    }

    /// Answers a few questions, and gives back what was asked.
    fn server(answers: Vec<(u16, &'static str, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/complete", server.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let answer = |(status, headers, body): (u16, &str, String)| {
                let (mut stream, _) = server.accept().unwrap();
                let mut asked = [0; 4000];
                let size = stream.read(&mut asked).unwrap();
                write!(stream, "HTTP/1.1 {status} OK\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                String::from_utf8_lossy(&asked[..size]).into_owned()
            };
            answers.into_iter().map(answer).collect()
        });
        (address, asked)
    }

    #[test]
    fn their_rules_are_kept() {
        const TIMES: &str = "Expires: Fri, 25 Dec 2026 14:31:07 GMT\r\nLast-Modified: Fri, 25 Dec 2026 13:59:01 GMT\r\n";
        let now = Utc::now().date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc();
        let (address, asked) = server(vec![(200, TIMES, answer(now).to_string()), (304, "Expires: Fri, 25 Dec 2026 15:02:00 GMT\r\n", String::new()), (200, TIMES, answer(now).to_string())]);
        let first = forecast_from(&address, "https://example.org/contact", &leeds(), None).unwrap();
        assert_eq!(first.until.unwrap().to_rfc3339(), "2026-12-25T14:31:07+00:00");
        let second = forecast_from(&address, "https://example.org/contact", &leeds(), Some(&first)).unwrap();
        assert_eq!(second.until.unwrap().to_rfc3339(), "2026-12-25T15:02:00+00:00");
        assert_eq!((&second.days, &second.made), (&first.days, &first.made));
        // Another place is asked for afresh.
        let york = Place { name: "York".into(), north: 53.96, east: -1.08 };
        forecast_from(&address, "https://example.org/contact", &york, Some(&first)).unwrap();
        let asked: Vec<String> = asked.join().unwrap().iter().map(|asked| asked.to_lowercase()).collect();
        assert!(asked[0].starts_with("get /complete?lat=53.80&lon=-1.55 "), "{}", asked[0]);
        assert!(asked.iter().all(|asked| asked.contains(&format!("user-agent: companiondesktop/{} https://example.org/contact\r\n", env!("CARGO_PKG_VERSION")))));
        assert!(!asked[0].contains("if-modified-since") && !asked[2].contains("if-modified-since"));
        assert!(asked[1].contains("if-modified-since: fri, 25 dec 2026 13:59:01 gmt\r\n"));
    }

    #[test]
    fn trouble_is_said_plainly() {
        for (status, words) in [(403, REFUSED), (429, REFUSED), (503, "not answering"), (304, "not answering"), (200, "can't read")] {
            let (address, _) = server(vec![(status, "", if status == 304 { String::new() } else { "<html>".into() })]);
            assert!(forecast_from(&address, "x", &leeds(), None).unwrap_err().contains(words));
        }
    }
}
