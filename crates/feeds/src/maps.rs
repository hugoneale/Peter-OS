//! What the map needs from the internet: pieces of the map, the way between two
//! places, and places by their names. All of it is made from OpenStreetMap.
//!
//! Each service has rules, and they were read on 25 December 2026:
//!
//! * OpenFreeMap gives the pieces to any program, sold or free, without a key or a
//!   limit. It has to be named on the map. <https://openfreemap.org/tos/>
//! * FOSSGIS, a German charity, works out the way. One question a second at most,
//!   a program that says its name, and no heavy use.
//!   <https://routing.openstreetmap.de/about.html>
//! * Nominatim finds addresses. One question a second at most, for all copies of a
//!   program together, asked only when somebody presses a button, and never while
//!   they type. <https://operations.osmfoundation.org/policies/nominatim/>
//!
//! The last two are run by volunteers for light use. Before many people have
//! Companion, both need a paid service or a server of our own. Only the addresses
//! below would change.

use companion_core::log;
use crate::{NO_ANSWER, Trouble, agent, body, weather};
use companion_core::{
    map::{How, Line, Spot, Step, Stop, Way, distance},
    weather::postcode,
};
use serde_json::Value;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

const PIECES: &str = "https://tiles.openfreemap.org/planet";
const WAYS: &str = "https://routing.openstreetmap.de";
const PLACES: &str = "https://nominatim.openstreetmap.org/search";

/// Shown on the map at all times, as the licence asks.
pub const CREDIT: &str = "OpenFreeMap © OpenMapTiles, data from OpenStreetMap";
pub const ABOUT: &str = "https://www.openstreetmap.org/copyright";

/// They asked us to stop, so they are left alone for an hour.
const REFUSED: Trouble = "The free map service is busy, and has asked me to wait. Please try again later.";
const STRANGE: Trouble = "The map service sent something I can't read. Please try again later.";

/// Only the name of the program. The contact address was given for the forecast,
/// and none of these services asks for one.
fn who() -> String {
    concat!("CompanionDesktop/", env!("CARGO_PKG_VERSION")).to_owned()
}

// ---- Pieces of the map ----------------------------------------------------

/// Fetches pieces. Shared between threads, so that a connection is used again.
pub struct Pieces {
    agent: ureq::Agent,
    service: String,
    /// The address changes every week, when the map is made afresh.
    pattern: Mutex<Option<(Instant, String)>>,
}

impl Default for Pieces {
    fn default() -> Self {
        Self::from(PIECES)
    }
}

impl Pieces {
    fn from(service: &str) -> Self {
        Self { agent: agent(0), service: service.to_owned(), pattern: Mutex::default() }
    }

    /// An empty answer is a place with nothing in it, such as the open sea.
    pub fn fetch(&self, z: u8, x: u32, y: u32) -> Result<Vec<u8>, Trouble> {
        let address = self.pattern()?.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string());
        let mut answer = self.agent.get(address).header("user-agent", who()).call().inspect_err(log::because("fetching a piece of the map")).map_err(|_| NO_ANSWER)?;
        match answer.status().as_u16() {
            200 => answer.body_mut().with_config().limit(8_000_000).read_to_vec().map_err(|_| NO_ANSWER),
            204 => Ok(Vec::new()),
            404 | 410 => {
                // Last week's address has gone.
                *self.pattern.lock().unwrap_or_else(|lock| lock.into_inner()) = None;
                Err(NO_ANSWER)
            }
            403 | 429 => Err(REFUSED),
            _ => Err(NO_ANSWER),
        }
    }

    fn pattern(&self) -> Result<String, Trouble> {
        // Held while it is asked for, so that only one thread asks.
        let mut pattern = self.pattern.lock().unwrap_or_else(|lock| lock.into_inner());
        if let Some((_, known)) = pattern.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(12 * 3600)) {
            return Ok(known.clone());
        }
        let answer = self.agent.get(&self.service).header("user-agent", who()).call().inspect_err(log::because("asking the map service")).map_err(|_| NO_ANSWER)?;
        if answer.status().as_u16() != 200 {
            return Err(NO_ANSWER);
        }
        let about: Value = serde_json::from_str(&body(answer)?).map_err(|_| STRANGE)?;
        let found = about["tiles"][0].as_str().ok_or(STRANGE)?;
        // Only from the same people, whatever the answer says.
        let home = self.service.trim_end_matches("planet");
        if !found.starts_with(home) || !["{z}", "{x}", "{y}"].iter().all(|part| found.contains(part)) {
            return Err(STRANGE);
        }
        *pattern = Some((Instant::now(), found.to_owned()));
        Ok(found.to_owned())
    }
}

// ---- Asking politely ------------------------------------------------------

/// When each of the two services may be asked again.
struct Turn(Mutex<Option<Instant>>);

static WAY_TURN: Turn = Turn(Mutex::new(None));
static PLACE_TURN: Turn = Turn(Mutex::new(None));

impl Turn {
    /// Waits for a turn, but not for an hour.
    fn wait(&self) -> Result<(), Trouble> {
        let mut next = self.0.lock().unwrap_or_else(|lock| lock.into_inner());
        let now = Instant::now();
        let left = next.map_or(Duration::ZERO, |next| next.saturating_duration_since(now));
        if left > Duration::from_secs(20) {
            return Err(REFUSED);
        }
        *next = Some(now + left + Duration::from_millis(1100));
        drop(next);
        std::thread::sleep(left);
        Ok(())
    }

    fn refused(&self) -> Trouble {
        *self.0.lock().unwrap_or_else(|lock| lock.into_inner()) = Some(Instant::now() + Duration::from_secs(3600));
        REFUSED
    }
}

// ---- The way --------------------------------------------------------------

/// The way by road or path through all of these, in order.
pub fn way(how: How, stops: &[Stop]) -> Result<Way, Trouble> {
    way_from(WAYS, &WAY_TURN, how, stops)
}

fn way_from(service: &str, turn: &Turn, how: How, stops: &[Stop]) -> Result<Way, Trouble> {
    let kind = match how {
        How::Drive => "car",
        How::Walk => "foot",
        How::Cycle => "bike",
        How::Ride | How::Own => return Err("There is no way to work out for this kind of journey."),
    };
    if stops.len() < 2 {
        return Err("A journey needs a start and an end.");
    }
    // To about ten metres, which is near enough to a front door.
    let through: Vec<String> = stops.iter().map(|stop| format!("{:.4},{:.4}", stop.spot.east, stop.spot.north)).collect();
    turn.wait()?;
    let request = agent(0).get(format!("{service}/routed-{kind}/route/v1/driving/{}", through.join(";"))).header("user-agent", who());
    let answer = request.query("overview", "full").query("geometries", "polyline").query("steps", "true").call().inspect_err(log::because("asking for a journey")).map_err(|_| NO_ANSWER)?;
    match answer.status().as_u16() {
        200 | 400 => {}
        403 | 429 => return Err(turn.refused()),
        _ => return Err("The service that works out the way is not answering. Please try again in a few minutes."),
    }
    let answer: Value = serde_json::from_str(&body(answer)?).map_err(|_| STRANGE)?;
    read_way(&answer, how, stops)
}

fn read_way(answer: &Value, how: How, stops: &[Stop]) -> Result<Way, Trouble> {
    match answer["code"].as_str() {
        Some("Ok") => {}
        Some("NoRoute" | "NoSegment") => return Err("I can't find a way between those places. Part of it may be over water, or somewhere without roads."),
        Some("TooBig") => return Err("That is too far for me to work out in one go. Please try a shorter journey."),
        _ => return Err(STRANGE),
    }
    // Out at sea, it quietly begins at the nearest coast instead.
    let far = answer["waypoints"].as_array().into_iter().flatten().filter_map(|point| point["distance"].as_f64()).any(|metres| metres > 3000.0);
    if far {
        return Err("One of those places is a long way from any road. Please choose somewhere nearer to one.");
    }
    let route = &answer["routes"][0];
    let number = |value: &Value| value.as_f64().filter(|number| (0.0..1e9).contains(number));
    let line = route["geometry"].as_str().and_then(Line::read).filter(|line| line.0.len() > 1).ok_or(STRANGE)?;
    let legs = route["legs"].as_array().ok_or(STRANGE)?;
    let mut steps: Vec<Step> = Vec::new();
    for (leg, stop) in legs.iter().zip(&stops[1..]) {
        for step in leg["steps"].as_array().ok_or(STRANGE)?.iter().take(2000) {
            let metres = number(&step["distance"]).ok_or(STRANGE)?;
            let place = &step["maneuver"]["location"];
            let spot = place[1].as_f64().zip(place[0].as_f64()).and_then(|(north, east)| Spot::checked(north, east)).ok_or(STRANGE)?;
            match (said(step, how, companion_core::map::short(&stop.name)), steps.last_mut()) {
                (Some(words), _) => steps.push(Step { words, metres, spot }),
                (None, Some(before)) => before.metres += metres,
                (None, None) => steps.push(Step { words: "Set off".into(), metres, spot }),
            }
        }
    }
    let far = if how == How::Drive { 12.0 } else { 4.0 };
    Ok(Way { line: line.thinned(far), metres: number(&route["distance"]).ok_or(STRANGE)?, seconds: number(&route["duration"]).ok_or(STRANGE)?, steps })
}

/// What to do, in words. `None` for what need not be said, which then belongs to
/// the step before it.
fn said(step: &Value, how: How, stop: &str) -> Option<String> {
    let text = |value: &Value| value.as_str().map(|text| text.chars().filter(|c| !c.is_control()).take(80).collect::<String>()).filter(|text| !text.trim().is_empty());
    let metres = step["distance"].as_f64().unwrap_or_default();
    let turn = &step["maneuver"];
    let (kind, way) = (turn["type"].as_str().unwrap_or_default(), turn["modifier"].as_str().unwrap_or_default());
    let name = text(&step["name"]);
    // Only the first of several numbers, as "A63; A64" is hard to hear.
    let number = text(&step["ref"]).map(|number| number.split(';').next().unwrap_or_default().trim().to_owned());
    let road = match (&name, &number) {
        (Some(name), Some(number)) if how == How::Drive && !name.contains(number.as_str()) => Some(format!("{name}, the {number}")),
        (Some(name), _) => Some(name.clone()),
        (None, Some(number)) if how == How::Drive => Some(format!("the {number}")),
        _ => None,
    };
    let onto = road.as_ref().map_or_else(String::new, |road| format!(" onto {road}"));
    let towards = text(&step["destinations"]).map(|to| to.rsplit(": ").next().unwrap_or_default().split(", ").take(2).collect::<Vec<_>>().join(" and ")).filter(|to| !to.is_empty()).map_or_else(String::new, |to| format!(", signed to {to}"));
    let side = if way.contains("left") { "left" } else if way.contains("right") { "right" } else { "" };
    // A path through a car park or a station has a dozen turns in a few steps.
    if road.is_none() && metres < 25.0 && !matches!(kind, "depart" | "arrive" | "roundabout" | "rotary") {
        return None;
    }
    Some(match kind {
        "depart" => match &road {
            Some(road) => format!("Set off along {road}"),
            None => "Set off".into(),
        },
        "arrive" => format!("You have reached {stop}{}", if side.is_empty() { String::new() } else { format!(", on your {side}") }),
        "exit roundabout" | "exit rotary" => return None,
        "roundabout" | "rotary" => match turn["exit"].as_u64() {
            Some(exit) => format!("At the roundabout, take the {} exit{onto}", nth(exit)),
            None => format!("Go round the roundabout{onto}"),
        },
        "new name" | "notification" if side.is_empty() || way.starts_with("slight") => format!("Carry on along {}", road?),
        "merge" => format!("Join {}", road.unwrap_or_else(|| "the main road".into())),
        "on ramp" => format!("Take the slip road{}{onto}{towards}", if side.is_empty() { String::new() } else { format!(" on the {side}") }),
        "off ramp" => format!("Leave by the slip road{}{onto}{towards}", if side.is_empty() { String::new() } else { format!(" on the {side}") }),
        "fork" => format!("Keep {}{onto}{towards}", if side.is_empty() { "straight on" } else { side }),
        _ => match way {
            "uturn" => format!("Turn round{onto}"),
            "slight left" | "slight right" => format!("Bear {side}{onto}"),
            "sharp left" | "sharp right" => format!("Turn sharp {side}{onto}"),
            _ if side.is_empty() => format!("Go straight on{onto}"),
            _ => format!("Turn {side}{onto}"),
        },
    })
}

fn nth(number: u64) -> String {
    let end = match (number % 10, number % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{number}{end}")
}

// ---- Places ---------------------------------------------------------------

/// Places with this name, the nearest to `near` first. It is only asked when the
/// user has pressed a button.
pub fn find(typed: &str, near: Option<Spot>) -> Result<Vec<Stop>, Trouble> {
    let typed = typed.trim();
    // British postcodes and towns come from another service, which has no limit.
    if let Some(code) = postcode(typed) {
        let found = weather::find(typed)?;
        return Ok(found.into_iter().map(|place| Stop { name: format!("{code}, {}", place.name), spot: Spot::new(place.north, place.east) }).collect());
    }
    find_at(PLACES, &PLACE_TURN, typed, near)
}

fn find_at(service: &str, turn: &Turn, typed: &str, near: Option<Spot>) -> Result<Vec<Stop>, Trouble> {
    if typed.is_empty() {
        return Ok(Vec::new());
    }
    turn.wait()?;
    let mut request = agent(0).get(service).header("user-agent", who()).header("accept-language", "en-GB,en").query("format", "jsonv2").query("addressdetails", "1").query("limit", "8");
    request = request.query("q", typed.chars().filter(|c| !c.is_control()).take(120).collect::<String>());
    if let Some(Spot { north, east }) = near {
        // Roughly which county is on the map, so that the right High Street is first.
        let (north, east) = (north.round(), east.round());
        request = request.query("viewbox", format!("{},{},{},{}", east - 1.0, north + 1.0, east + 1.0, north - 1.0));
    }
    let answer = request.call().inspect_err(log::because("looking for a place on the map")).map_err(|_| NO_ANSWER)?;
    match answer.status().as_u16() {
        200 => {}
        403 | 429 => return Err(turn.refused()),
        _ => return Err(NO_ANSWER),
    }
    let answer: Value = serde_json::from_str(&body(answer)?).map_err(|_| STRANGE)?;
    let mut found: Vec<Stop> = Vec::new();
    for stop in answer.as_array().ok_or(STRANGE)?.iter().filter_map(read_place) {
        // A road is in several pieces, and each comes by itself.
        if !found.iter().any(|known| known.name == stop.name && known.spot.to(stop.spot) < 2000.0) {
            found.push(stop);
        }
    }
    if let Some(near) = near {
        // Only between those with the same name. Otherwise theirs is the better order.
        let first = found.first().map(|stop| companion_core::map::short(&stop.name).to_lowercase());
        found.sort_by_key(|stop| {
            let same = Some(companion_core::map::short(&stop.name).to_lowercase()) == first;
            (!same, if same { stop.spot.to(near) as u64 / 1000 } else { 0 })
        });
    }
    Ok(found)
}

fn read_place(found: &Value) -> Option<Stop> {
    let text = |value: &Value| value.as_str().map(|text| text.chars().filter(|c| !c.is_control()).take(80).collect::<String>()).filter(|text| !text.is_empty());
    let side = |name: &str| found[name].as_str()?.parse::<f64>().ok();
    let spot = Spot::checked(side("lat")?, side("lon")?)?;
    let address = &found["address"];
    let house = text(&address["house_number"]).zip(text(&address["road"])).map(|(number, road)| format!("{number} {road}"));
    let mut parts: Vec<String> = [text(&found["name"]), house.or_else(|| text(&address["road"]))].into_iter().flatten().collect();
    parts.extend(["city", "town", "village", "hamlet", "county"].iter().find_map(|name| text(&address[*name])));
    if address["country_code"].as_str() != Some("gb") {
        parts.extend(text(&address["country"]));
    }
    let mut name: Vec<String> = Vec::new();
    for part in parts {
        if !name.contains(&part) {
            name.push(part);
        }
    }
    // Two of them can be close together, and only what they are tells them apart.
    if found["type"].as_str() == Some("bus_stop") {
        name[..1].iter_mut().for_each(|first| first.push_str(" bus stop"));
    }
    (!name.is_empty()).then(|| Stop { name: name.join(", "), spot })
}

// ---- Trying them all ------------------------------------------------------

/// Whether each service answers from this computer, for `--check-map`. It asks
/// about York, and never about the user.
pub fn reachable() -> Vec<(&'static str, Result<String, Trouble>)> {
    let station = Stop { name: "York station".into(), spot: Spot::new(53.9583, -1.0932) };
    let minster = Stop { name: "York Minster".into(), spot: Spot::new(53.9623, -1.0819) };
    let route = |how| way(how, &[station.clone(), minster.clone()]).map(|way| format!("{} in {} steps", distance(way.metres), way.steps.len()));
    vec![
        ("The map", Pieces::default().fetch(14, 8142, 5264).map(|piece| format!("{} bytes", piece.len()))),
        ("Ways by car", route(How::Drive)),
        ("Ways on foot", route(How::Walk)),
        ("Ways by bicycle", route(How::Cycle)),
        ("Places by name", find("York Minster", Some(station.spot)).map(|found| found.first().map_or_else(|| "nothing found".into(), |stop| stop.name.clone()))),
        ("Places by postcode", find("YO1 7HH", None).map(|found| found.first().map_or_else(|| "nothing found".into(), |stop| stop.name.clone()))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read as _, Write as _};

    fn server(answers: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", server.local_addr().unwrap());
        let home = address.clone();
        let asked = std::thread::spawn(move || {
            let answer = |(status, body): (u16, String)| {
                let (mut stream, _) = server.accept().unwrap();
                let mut asked = [0; 4000];
                let size = stream.read(&mut asked).unwrap();
                let body = body.replace("HOME", &home);
                write!(stream, "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                String::from_utf8_lossy(&asked[..size]).into_owned()
            };
            answers.into_iter().map(answer).collect()
        });
        (address, asked)
    }

    fn stops() -> Vec<Stop> {
        vec![Stop { name: "York station".into(), spot: Spot::new(53.9583, -1.0932) }, Stop { name: "Leeds station, New Station Street".into(), spot: Spot::new(53.7947, -1.5478) }]
    }

    /// The turns of a real answer from York to Leeds, on 25 December 2026.
    fn answer() -> Value {
        let step = |kind: &str, way: &str, exit: u64, name: &str, number: &str, to: &str, metres: f64| {
            let mut step = json!({ "maneuver": { "type": kind, "modifier": way, "location": [-1.09, 53.95] }, "name": name, "distance": metres, "duration": 5.0, "driving_side": "right" });
            for (key, value) in [("ref", number), ("destinations", to)] {
                if !value.is_empty() {
                    step[key] = value.into();
                }
            }
            if exit > 0 {
                step["maneuver"]["exit"] = exit.into();
            }
            step
        };
        json!({ "code": "Ok", "waypoints": [{ "distance": 50.2 }, { "distance": 29.4 }], "routes": [{ "geometry": "kvihIbotEUCg@C", "distance": 43966.6, "duration": 2309.2, "legs": [{ "steps": [
            step("depart", "left", 0, "Tea Room Square", "", "", 11.0),
            step("turn", "right", 0, "", "", "", 8.0),
            step("turn", "right", 0, "Station Road", "A1036", "", 208.0),
            step("new name", "slight left", 0, "Queen Street", "A1036", "", 142.0),
            step("rotary", "left", 2, "Tadcaster Road", "A1036", "", 48.0),
            step("exit rotary", "left", 2, "Tadcaster Road", "A1036", "", 728.0),
            step("on ramp", "straight", 0, "", "A64", "", 98.0),
            step("fork", "slight right", 0, "", "A64", "", 17405.0),
            step("off ramp", "slight left", 0, "", "", "A63: Leeds, Skelton Lake Services", 598.0),
            step("merge", "slight left", 0, "South Accommodation Road", "A61", "", 277.0),
            step("something new", "sharp left", 0, "Kirkgate", "", "", 181.0),
            step("arrive", "right", 0, "Sandford Street", "", "", 0.0),
        ] }] }] })
    }

    #[test]
    fn the_way_is_told_in_plain_words() {
        let way = read_way(&answer(), How::Drive, &stops()).unwrap();
        let words: Vec<&str> = way.steps.iter().map(|step| step.words.as_str()).collect();
        assert_eq!(words, [
            "Set off along Tea Room Square",
            "Turn right onto Station Road, the A1036",
            "Carry on along Queen Street, the A1036",
            "At the roundabout, take the 2nd exit onto Tadcaster Road, the A1036",
            "Take the slip road onto the A64",
            "Keep right onto the A64",
            "Leave by the slip road on the left, signed to Leeds and Skelton Lake Services",
            "Join South Accommodation Road, the A61",
            "Turn sharp left onto Kirkgate",
            "You have reached Leeds station, on your right",
        ]);
        // What is left out still counts towards how far it is.
        assert_eq!((way.steps[0].metres, way.steps[3].metres), (19.0, 776.0));
        assert_eq!(way.steps[3].said(), "At the roundabout, take the 2nd exit onto Tadcaster Road, the A1036, then go on for 0.5 miles.");
        let walk = read_way(&answer(), How::Walk, &stops()).unwrap();
        assert_eq!(walk.steps[1].words, "Turn right onto Station Road");
    }

    #[test]
    fn a_way_that_makes_no_sense_is_refused() {
        let mut sea = answer();
        sea["waypoints"][0]["distance"] = 1_300_000.0.into();
        assert!(read_way(&sea, How::Drive, &stops()).unwrap_err().contains("long way from any road"));
        assert!(read_way(&json!({ "code": "NoRoute" }), How::Drive, &stops()).unwrap_err().contains("can't find a way"));
        for (place, value) in [("/routes/0/geometry", json!("\u{1}")), ("/routes/0/distance", json!(-4)), ("/routes/0/legs", json!(null)), ("/routes/0/legs/0/steps/1/maneuver/location", json!([900, 2]))] {
            let mut bad = answer();
            *bad.pointer_mut(place).unwrap() = value;
            assert_eq!(read_way(&bad, How::Drive, &stops()).unwrap_err(), STRANGE, "{place}");
        }
    }

    #[test]
    fn their_rules_are_kept() {
        let turn = Turn(Mutex::new(None));
        let (address, asked) = server(vec![(200, answer().to_string()), (200, answer().to_string()), (429, String::new())]);
        let started = Instant::now();
        way_from(&address, &turn, How::Walk, &stops()).unwrap();
        way_from(&address, &turn, How::Drive, &stops()).unwrap();
        assert!(started.elapsed() > Duration::from_secs(1), "one a second");
        assert_eq!(way_from(&address, &turn, How::Drive, &stops()).unwrap_err(), REFUSED);
        // After that nobody is asked at all, so there is no fourth question.
        assert_eq!(way_from(&address, &turn, How::Drive, &stops()).unwrap_err(), REFUSED);
        let asked = asked.join().unwrap();
        assert!(asked[0].starts_with("GET /routed-foot/route/v1/driving/-1.0932,53.9583;-1.5478,53.7947?overview=full&geometries=polyline&steps=true "), "{}", asked[0]);
        assert!(asked[1].contains("/routed-car/") && asked.iter().all(|asked| asked.to_lowercase().contains("user-agent: companiondesktop/")));
        assert!(way(How::Ride, &stops()).is_err());
    }

    #[test]
    fn places_are_named_as_people_would() {
        // From a real answer about York Hospital.
        let place = |name: &str, kind: &str, north: &str, east: &str, address: Value| json!({ "name": name, "type": kind, "lat": north, "lon": east, "address": address });
        let list = json!([
            place("York Hospital", "hospital", "43.1420755", "-70.6517954", json!({ "road": "Loving Kindness Way", "town": "York", "country": "United States", "country_code": "us" })),
            place("York Hospital", "industrial", "53.9683808", "-1.0826900", json!({ "road": "Bridge Lane", "city": "York", "country": "United Kingdom", "country_code": "gb" })),
            place("", "house", "53.96", "-1.08", json!({ "house_number": "12", "road": "Gillygate", "city": "York", "country_code": "gb" })),
            place("York Hospital", "bus_stop", "53.9688714", "-1.0815047", json!({ "road": "Wigginton Road", "city": "York", "country_code": "gb" })),
            place("Nowhere", "house", "953", "0", json!({})),
        ]);
        let (address, asked) = server(vec![(200, list.to_string())]);
        let found = find_at(&address, &Turn(Mutex::new(None)), "York Hospital & more", Some(Spot::new(53.96, -1.08))).unwrap();
        let names: Vec<&str> = found.iter().map(|stop| stop.name.as_str()).collect();
        assert_eq!(names, ["York Hospital, Bridge Lane, York", "York Hospital, Loving Kindness Way, York, United States", "12 Gillygate, York", "York Hospital bus stop, Wigginton Road, York"]);
        let asked = asked.join().unwrap();
        assert!(asked[0].contains("q=York%20Hospital%20%26%20more") || asked[0].contains("q=York+Hospital+%26+more"), "{}", asked[0]);
        assert!(asked[0].contains("viewbox=-2") && !asked[0].contains("53.96"), "only roughly where the map is: {}", asked[0]);
    }

    #[test]
    fn pieces_come_only_from_where_they_should() {
        let about = |pattern: &str| (200, json!({ "tiles": [pattern] }).to_string());
        let (address, asked) = server(vec![about("HOME/planet/20261220/{z}/{x}/{y}.pbf"), (200, "one".into()), (404, String::new()), about("HOME/planet/20261227/{z}/{x}/{y}.pbf"), (200, "two".into())]);
        let pieces = Pieces::from(&format!("{address}/planet"));
        assert_eq!(pieces.fetch(14, 8142, 5264).unwrap(), b"one");
        // A week later it has moved, and the new address is asked for.
        assert!(pieces.fetch(3, 1, 2).is_err());
        assert_eq!(pieces.fetch(3, 1, 2).unwrap(), b"two");
        let asked = asked.join().unwrap();
        assert!(asked[1].starts_with("GET /planet/20261220/14/8142/5264.pbf ") && asked[4].starts_with("GET /planet/20261227/3/1/2.pbf "));
        for bad in ["https://elsewhere.test/{z}/{x}/{y}", "HOME/planet/{z}/{x}"] {
            let (address, _) = server(vec![about(bad)]);
            assert_eq!(Pieces::from(&format!("{address}/planet")).fetch(1, 1, 1).unwrap_err(), STRANGE);
        }
    }

    #[test]
    fn numbers_are_said_properly() {
        assert_eq!([1, 2, 3, 4, 11, 21].map(nth), ["1st", "2nd", "3rd", "4th", "11th", "21st"]);
    }
}
