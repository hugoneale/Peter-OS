//! The Met Office's forecast, with the user's own free key.

use companion_core::log;
use crate::{NO_ANSWER, Trouble, agent, body};
use chrono::{DateTime, Local, NaiveDateTime, Utc};
use companion_core::weather::{Day, Forecast, Hour, Maker, Place, postcode};
use serde_json::Value;

const SERVICE: &str = "https://data.hub.api.metoffice.gov.uk/sitespecific/v0/point";
const PLACES: &str = "https://api.postcodes.io";
/// Where a key comes from.
pub const KEY_PAGE: &str = "https://datahub.metoffice.gov.uk/";

const MILES: f64 = 2.236_936;

/// Three small questions: each day, every hour for two days, and every three
/// hours for the rest, which is where the rainfall comes from.
pub fn forecast(place: &Place, key: &str) -> Result<Forecast, Trouble> {
    forecast_from(SERVICE, place, key)
}

fn forecast_from(service: &str, place: &Place, key: &str) -> Result<Forecast, Trouble> {
    let agent = agent(0);
    let get = |what: &str| {
        // To about a kilometre, which is as fine as a forecast is.
        let request = agent.get(format!("{service}/{what}")).header("apikey", key.trim()).header("accept", "application/json");
        let request = request.query("excludeParameterMetadata", "true").query("includeLocationName", "false");
        let answer = request.query("latitude", format!("{:.2}", place.north)).query("longitude", format!("{:.2}", place.east)).call().inspect_err(log::because("asking the Met Office")).map_err(|_| NO_ANSWER)?;
        match answer.status().as_u16() {
            200 => serde_json::from_str::<Value>(&body(answer)?).map_err(|_| "The Met Office sent something I can't read. I will try again later."),
            401 | 403 => Err("The Met Office did not accept the key. Please check that you copied all of it, and chose the free Site Specific plan."),
            429 => Err("The free forecasts for today are used up. There will be more tomorrow."),
            _ => Err("The Met Office is not answering at the moment. I will try again later."),
        }
    };
    let daily = get("daily")?;
    let hourly = get("hourly")?;
    let three = get("three-hourly").unwrap_or(Value::Null);
    read(place, &daily, &hourly, &three).ok_or("The Met Office sent something I can't read. I will try again later.")
}

fn times(answer: &Value) -> Vec<(DateTime<Utc>, &Value)> {
    let list = answer.pointer("/features/0/properties/timeSeries").and_then(Value::as_array);
    list.into_iter().flatten().take(400).filter_map(|entry| Some((when(entry["time"].as_str()?)?, entry))).collect()
}

/// They leave the seconds out, as in "2026-12-24T09:00Z".
fn when(text: &str) -> Option<DateTime<Utc>> {
    let short = NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%MZ").map(|time| time.and_utc());
    short.ok().or_else(|| DateTime::parse_from_rfc3339(text).ok().map(|time| time.to_utc()))
}

fn read(place: &Place, daily: &Value, hourly: &Value, three: &Value) -> Option<Forecast> {
    let number = |entry: &Value, name: &str, least: f64, most: f64| entry[name].as_f64().filter(|value| (least..=most).contains(value));
    let hours: Vec<Hour> = times(hourly)
        .into_iter()
        .map(|(time, entry)| Hour {
            time,
            code: entry["significantWeatherCode"].as_i64().unwrap_or(-1),
            warmth: number(entry, "screenTemperature", -90.0, 70.0),
            feels: number(entry, "feelsLikeTemperature", -110.0, 80.0),
            chance: number(entry, "probOfPrecipitation", 0.0, 100.0),
            rain: number(entry, "totalPrecipAmount", 0.0, 1000.0),
            wind: number(entry, "windSpeed10m", 0.0, 150.0).map(|speed| speed * MILES),
        })
        .collect();
    let threes = times(three);
    let days: Vec<Day> = times(daily)
        .into_iter()
        .map(|(time, entry)| {
            let date = time.date_naive();
            // An amount is for the time that ends then, so midnight belongs to the day before.
            let on_day = |time: DateTime<Utc>| (time - chrono::Duration::minutes(1)).with_timezone(&Local).date_naive() == date;
            let sum = |amounts: Vec<Option<f64>>, whole: usize| (amounts.len() >= whole).then(|| amounts.into_iter().flatten().sum::<f64>());
            let from_hours = sum(hours.iter().filter(|hour| on_day(hour.time)).map(|hour| hour.rain).collect(), 23);
            let from_threes = || sum(threes.iter().filter(|(time, _)| on_day(*time)).map(|(_, entry)| number(entry, "totalPrecipAmount", 0.0, 1000.0)).collect(), 7);
            // What is left of today still says something.
            let rest = || sum(hours.iter().filter(|hour| on_day(hour.time)).map(|hour| hour.rain).collect(), 1).filter(|_| date == Local::now().date_naive());
            Day {
                date,
                code: entry["daySignificantWeatherCode"].as_i64().or(entry["nightSignificantWeatherCode"].as_i64()).unwrap_or(-1),
                night_code: entry["nightSignificantWeatherCode"].as_i64(),
                high: number(entry, "dayMaxScreenTemperature", -90.0, 70.0),
                low: number(entry, "nightMinScreenTemperature", -90.0, 70.0),
                chance: number(entry, "dayProbabilityOfPrecipitation", 0.0, 100.0).or(number(entry, "dayProbabilityOfRain", 0.0, 100.0)),
                rain: from_hours.or_else(from_threes).or_else(rest),
                wind: number(entry, "midday10MWindSpeed", 0.0, 150.0).map(|speed| speed * MILES),
                gust: number(entry, "midday10MWindGust", 0.0, 200.0).map(|speed| speed * MILES),
                from: number(entry, "midday10MWindDirection", 0.0, 360.0),
                humidity: number(entry, "middayRelativeHumidity", 0.0, 100.0),
            }
        })
        .collect();
    (!days.is_empty()).then(|| Forecast { place: place.clone(), fetched: Utc::now(), days, hours, maker: Maker::MetOffice, until: None, made: None })
}

/// Finds a place by its postcode or name. Only that is sent.
pub fn find(typed: &str) -> Result<Vec<Place>, Trouble> {
    find_at(PLACES, typed)
}

fn find_at(service: &str, typed: &str) -> Result<Vec<Place>, Trouble> {
    let request = match postcode(typed) {
        Some(code) => agent(0).get(format!("{service}/postcodes/{}", code.replace(' ', "%20"))),
        None => agent(0).get(format!("{service}/places")).query("limit", "6").query("q", typed.trim().chars().take(60).collect::<String>()),
    };
    let answer = request.call().inspect_err(log::because("asking about a place for the weather")).map_err(|_| NO_ANSWER)?;
    let answer: Value = match answer.status().as_u16() {
        200 => serde_json::from_str(&body(answer)?).map_err(|_| NO_ANSWER)?,
        400 | 404 => return Ok(Vec::new()),
        _ => return Err(NO_ANSWER),
    };
    let result = &answer["result"];
    let list: Vec<&Value> = result.as_array().map_or_else(|| vec![result], |list| list.iter().collect());
    let text = |value: &Value| value.as_str().map(|text| text.chars().filter(|c| !c.is_control()).take(60).collect::<String>()).filter(|text| !text.is_empty());
    let place = |found: &&Value| {
        let near = text(&found["admin_district"]).or(text(&found["district_borough"])).or(text(&found["county_unitary"])).or(text(&found["region"]));
        let name = text(&found["name_1"]).or(text(&found["parish"]).filter(|parish| !parish.contains("unparished"))).or(near.clone())?;
        let name = near.filter(|near| *near != name).map_or(name.clone(), |near| format!("{name}, {near}"));
        let (north, east) = (found["latitude"].as_f64()?, found["longitude"].as_f64()?);
        ((-90.0..=90.0).contains(&north) && (-180.0..=180.0).contains(&east)).then_some(Place { name, north, east })
    };
    Ok(list.iter().filter_map(place).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read as _, Write as _};

    /// Answers a few questions, and gives back what was asked.
    fn server(answers: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", server.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let answer = |(status, body): (u16, String)| {
                let (mut stream, _) = server.accept().unwrap();
                let mut asked = [0; 4000];
                let size = stream.read(&mut asked).unwrap();
                write!(stream, "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                String::from_utf8_lossy(&asked[..size]).into_owned()
            };
            answers.into_iter().map(answer).collect()
        });
        (address, asked)
    }

    fn series(entries: Vec<Value>) -> String {
        json!({ "type": "FeatureCollection", "features": [{ "properties": { "timeSeries": entries } }] }).to_string()
    }

    #[test]
    fn a_forecast_is_asked_for_and_read() {
        let hours = (0..24).map(|hour| json!({ "time": format!("2026-01-10T{hour:02}:00Z"), "screenTemperature": 4.5, "totalPrecipAmount": 0.5, "significantWeatherCode": 12, "windSpeed10m": 10.0 })).collect();
        let days = vec![
            json!({ "time": "2026-01-10T00:00Z", "daySignificantWeatherCode": 12, "nightSignificantWeatherCode": 0, "dayMaxScreenTemperature": 6.4, "nightMinScreenTemperature": -1.2, "dayProbabilityOfPrecipitation": 80, "midday10MWindSpeed": 10.0, "midday10MWindDirection": 225 }),
            json!({ "time": "2026-01-11T00:00Z", "daySignificantWeatherCode": 1, "dayMaxScreenTemperature": 900.0 }),
        ];
        let (address, asked) = server(vec![(200, series(days)), (200, series(hours)), (500, String::new())]);
        let place = Place { name: "Leeds".into(), north: 53.7997, east: -1.5492 };
        let forecast = forecast_from(&address, &place, " secret ").unwrap();
        let asked = asked.join().unwrap();
        assert!(asked[0].starts_with("GET /daily?excludeParameterMetadata=true&includeLocationName=false&latitude=53.80&longitude=-1.55 "), "{}", asked[0]);
        assert!(asked.iter().all(|asked| asked.to_lowercase().contains("apikey: secret\r\n")));
        assert_eq!(forecast.days.len(), 2);
        let first = &forecast.days[0];
        assert_eq!((first.high, first.low, first.chance), (Some(6.4), Some(-1.2), Some(80.0)));
        assert!((first.rain.unwrap() - 11.5).abs() < 0.6 && (first.wind.unwrap() - 22.4).abs() < 0.1);
        // Nonsense is left out.
        assert_eq!((forecast.days[1].high, forecast.days[1].rain), (None, None));
        assert_eq!(forecast.hours.len(), 24);
        assert_eq!(forecast.said(first.date).unwrap(), "Saturday. Light rain, up to 6 degrees, and down to -1 at night. The chance of rain is 80 percent.");
    }

    #[test]
    fn trouble_is_said_plainly() {
        let place = Place { name: "Leeds".into(), north: 53.8, east: -1.5 };
        for (status, words) in [(401, "did not accept the key"), (429, "used up"), (503, "not answering")] {
            let (address, _) = server(vec![(status, "no".into())]);
            assert!(forecast_from(&address, &place, "x").unwrap_err().contains(words));
        }
        let (address, _) = server(vec![(200, "<html>".into())]);
        assert!(forecast_from(&address, &place, "x").unwrap_err().contains("can't read"));
    }

    #[test]
    fn a_place_is_found_by_postcode_or_name() {
        let one = json!({ "result": { "postcode": "LS1 4AP", "latitude": 53.79, "longitude": -1.55, "admin_district": "Leeds", "parish": "Leeds, unparished area" } }).to_string();
        let many = json!({ "result": [{ "name_1": "Otley", "district_borough": "Leeds", "latitude": 53.9, "longitude": -1.69 }, { "name_1": "Nowhere" }] }).to_string();
        let (address, asked) = server(vec![(200, one), (200, many), (404, "{}".into())]);
        assert_eq!(find_at(&address, "ls14ap").unwrap()[0].name, "Leeds");
        let found = find_at(&address, "Otley").unwrap();
        assert_eq!((found.len(), found[0].name.as_str()), (1, "Otley, Leeds"));
        assert!(find_at(&address, "LS99 9ZZ").unwrap().is_empty());
        let asked = asked.join().unwrap();
        assert!(asked[0].starts_with("GET /postcodes/LS1%204AP ") && asked[1].starts_with("GET /places?limit=6&q=Otley "));
    }
}
