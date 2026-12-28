//! What programmes and films there are, with their pictures, and which service
//! has them. Programmes are from TVmaze, which needs no key. Films are from The
//! Movie Database and videos from YouTube, each with a key of the user's own.
//!
//! Their rules: <https://www.tvmaze.com/api>, whose data is shared under CC BY-SA,
//! <https://www.themoviedb.org/api-terms-of-use>, and
//! <https://developers.google.com/youtube/terms/developer-policies>. Each has to
//! be named where its answers are shown.

use crate::{NO_ANSWER, Trouble, agent, body};
use chrono::{Datelike, NaiveDate};
use companion_core::{
    log,
    watch::{Episode, Found, Service, Show, Source, on_iplayer, own_page, plain},
};
use serde_json::Value;
use std::io::Read;

const PROGRAMMES: &str = "https://api.tvmaze.com";
const FILMS: &str = "https://api.themoviedb.org/3";
const VIDEOS: &str = "https://www.googleapis.com/youtube/v3";

pub const FILM_KEY_PAGE: &str = "https://www.themoviedb.org/settings/api";
pub const VIDEO_KEY_PAGE: &str = "https://console.cloud.google.com/apis/library/youtube.googleapis.com";

const BUSY: Trouble = "Too many things have been asked for at once. Please try again in a minute.";
const REFUSED: Trouble = "The key was not accepted. Please check it, or make a new one.";
const STRANGE: Trouble = "I was sent something I can't read. Please try again later.";

/// Where a key goes in a question.
enum Key<'a> {
    None,
    Bearer(&'a str),
    Google(&'a str),
}

fn ask(address: &str, with: &[(&str, &str)], key: Key) -> Result<Value, Trouble> {
    // A key never follows a redirect to somewhere else. None of these needs one.
    let mut request = agent(0).get(address).header("accept", "application/json");
    for (name, value) in with {
        request = request.query(*name, *value);
    }
    request = match key {
        Key::None => request,
        Key::Bearer(key) => request.header("authorization", format!("Bearer {key}")),
        Key::Google(key) => request.header("x-goog-api-key", key),
    };
    let answer = request.call().inspect_err(log::because("asking what there is to watch")).map_err(|_| NO_ANSWER)?;
    match answer.status().as_u16() {
        200 => serde_json::from_str(&body(answer)?).inspect_err(log::because("understanding what there is to watch")).map_err(|_| STRANGE),
        429 => Err(BUSY),
        400 | 401 | 403 => Err(REFUSED),
        _ => Err("The list of programmes is not answering at the moment. Please try again later."),
    }
}

fn words(value: &Value, most: usize) -> String {
    plain(value.as_str().unwrap_or_default()).chars().filter(|c| !c.is_control()).take(most).collect()
}

fn year(value: &Value) -> Option<i32> {
    value.as_str()?.get(..4)?.parse().ok()
}

fn day(value: &Value) -> Option<NaiveDate> {
    value.as_str()?.parse().ok()
}

fn small(value: &Value) -> u32 {
    value.as_u64().and_then(|number| u32::try_from(number).ok()).unwrap_or(0)
}

/// Only from the places these catalogues keep their pictures.
fn picture(address: &Value) -> Option<String> {
    let address = address.as_str()?;
    let address = address.strip_prefix("http://").map_or_else(|| address.to_owned(), |rest| format!("https://{rest}"));
    is_picture(&address).then_some(address)
}

fn is_picture(address: &str) -> bool {
    ["https://static.tvmaze.com/", "https://image.tmdb.org/t/p/", "https://i.ytimg.com/"].iter().any(|start| address.starts_with(start)) && address.len() < 300 && address.is_ascii()
}

// ---- Programmes ----------------------------------------------------------

fn programme(show: &Value) -> Option<Show> {
    let id = show["id"].as_u64()?.to_string();
    let name = words(&show["name"], 120);
    let channel = [&show["webChannel"]["name"], &show["network"]["name"]].into_iter().map(|name| words(name, 60)).find(|name| !name.is_empty()).unwrap_or_default();
    let genres = show["genres"].as_array().into_iter().flatten().map(|sort| words(sort, 30));
    let mut sorts: Vec<String> = genres.filter(|sort| !sort.is_empty()).take(5).collect();
    let kind = words(&show["type"], 30);
    if sorts.is_empty() && !kind.is_empty() && kind != "Scripted" {
        sorts.push(kind);
    }
    Some(Show {
        source: Source::Programmes,
        id,
        year: year(&show["premiered"]),
        about: words(&show["summary"], 900),
        sorts,
        channel,
        picture: picture(&show["image"]["medium"]),
        large: picture(&show["image"]["original"]),
        page: show["officialSite"].as_str().and_then(own_page),
        on: Vec::new(),
        name,
    })
    .filter(|show| !show.name.is_empty())
}

fn is_for_adults(show: &Value) -> bool {
    show["genres"].as_array().into_iter().flatten().any(|sort| sort == "Adult")
}

pub fn programmes(sought: &str) -> Result<Vec<Show>, Trouble> {
    programmes_from(PROGRAMMES, sought)
}

fn programmes_from(service: &str, sought: &str) -> Result<Vec<Show>, Trouble> {
    let answer = ask(&format!("{service}/search/shows"), &[("q", sought)], Key::None)?;
    Ok(answer.as_array().ok_or(STRANGE)?.iter().map(|found| &found["show"]).filter(|show| !is_for_adults(show)).filter_map(programme).take(20).collect())
}

/// Programmes that are on British television today, each once. The news and the
/// like are left out, because there is a screen for those.
pub fn today(date: NaiveDate) -> Result<Vec<Show>, Trouble> {
    today_from(PROGRAMMES, date)
}

fn today_from(service: &str, date: NaiveDate) -> Result<Vec<Show>, Trouble> {
    let answer = ask(&format!("{service}/schedule"), &[("country", "GB"), ("date", &date.to_string())], Key::None)?;
    let mut shows: Vec<Show> = Vec::new();
    for one in answer.as_array().ok_or(STRANGE)? {
        let show = &one["show"];
        if ["News", "Sports", "Talk Show"].iter().any(|kind| show["type"] == *kind) || is_for_adults(show) {
            continue;
        }
        if let Some(show) = programme(show).filter(|show| show.picture.is_some() && !shows.iter().any(|one| one.is(show))) {
            shows.push(show);
        }
    }
    shows.truncate(60);
    Ok(shows)
}

/// Every episode, in order.
pub fn episodes(show: &Show) -> Result<Vec<Episode>, Trouble> {
    episodes_from(PROGRAMMES, show)
}

fn episodes_from(service: &str, show: &Show) -> Result<Vec<Episode>, Trouble> {
    let answer = ask(&format!("{service}/shows/{}/episodes", number(show)?), &[], Key::None)?;
    let list = answer.as_array().ok_or(STRANGE)?.iter().take(20_000).filter(|one| one["season"].is_u64() && one["number"].is_u64());
    let mut list: Vec<Episode> = list
        .map(|one| Episode { season: small(&one["season"]), number: small(&one["number"]), name: words(&one["name"], 120), about: words(&one["summary"], 600), shown: day(&one["airdate"]), picture: picture(&one["image"]["medium"]) })
        .collect();
    list.sort_by_key(|one| (one.season, one.number));
    Ok(list)
}

fn number(show: &Show) -> Result<u64, Trouble> {
    show.id.parse().map_err(|_| STRANGE)
}

// ---- Films ---------------------------------------------------------------

/// The names The Movie Database has for the services, as they are in Britain.
fn service_named(name: &str) -> Option<Service> {
    match name {
        "ITVX" | "ITVX Premium" => Some(Service::Itvx),
        "My5" | "5" => Some(Service::Five),
        name => Service::of_channel(name),
    }
}

pub fn films(sought: &str, key: &str) -> Result<Vec<Show>, Trouble> {
    films_from(FILMS, sought, key)
}

fn films_from(service: &str, sought: &str, key: &str) -> Result<Vec<Show>, Trouble> {
    let answer = ask(&format!("{service}/search/movie"), &[("query", sought), ("region", "GB"), ("language", "en-GB"), ("include_adult", "false")], Key::Bearer(key))?;
    let list = answer["results"].as_array().ok_or(STRANGE)?;
    Ok(list.iter().filter(|film| film["adult"] != true).filter_map(film).take(12).collect())
}

fn film(film: &Value) -> Option<Show> {
    let at = |size: &str, path: &Value| picture(&Value::String(format!("https://image.tmdb.org/t/p/{size}{}", path.as_str()?)));
    let name = words(&film["title"], 120);
    (!name.is_empty()).then(|| Show {
        source: Source::Films,
        id: film["id"].as_u64().unwrap_or_default().to_string(),
        name,
        year: year(&film["release_date"]),
        about: words(&film["overview"], 900),
        picture: at("w342", &film["poster_path"]),
        large: at("w780", &film["backdrop_path"]).or_else(|| at("w500", &film["poster_path"])),
        ..Show::default()
    })
}

/// The services in Britain that show a film without paying for it by itself.
pub fn film_is_on(show: &Show, key: &str) -> Result<Vec<Service>, Trouble> {
    film_is_on_from(FILMS, show, key)
}

fn film_is_on_from(service: &str, show: &Show, key: &str) -> Result<Vec<Service>, Trouble> {
    let answer = ask(&format!("{service}/movie/{}/watch/providers", number(show)?), &[], Key::Bearer(key))?;
    let here = &answer["results"]["GB"];
    let mut on = Vec::new();
    for one in ["flatrate", "free", "ads"].iter().filter_map(|how| here[*how].as_array()).flatten() {
        if let Some(service) = one["provider_name"].as_str().and_then(service_named).filter(|service| !on.contains(service)) {
            on.push(service);
        }
    }
    Ok(on)
}

/// More pictures of it, the first ones first.
pub fn pictures(show: &Show, key: Option<&str>) -> Result<Vec<String>, Trouble> {
    pictures_from((PROGRAMMES, FILMS), show, key)
}

const MOST_PICTURES: usize = 8;

fn pictures_from((programmes, films): (&str, &str), show: &Show, key: Option<&str>) -> Result<Vec<String>, Trouble> {
    Ok(match (show.source, key) {
        (Source::Programmes, _) => {
            let answer = ask(&format!("{programmes}/shows/{}/images", number(show)?), &[], Key::None)?;
            let list = answer.as_array().ok_or(STRANGE)?;
            // Scenes from it say more than another poster does.
            let of = |kind: &'static str| list.iter().filter(move |one| one["type"] == kind);
            of("background").chain(of("poster").skip(1)).filter_map(|one| picture(&one["resolutions"]["medium"]["url"]).or_else(|| picture(&one["resolutions"]["original"]["url"]))).take(MOST_PICTURES).collect()
        }
        (Source::Films, Some(key)) => {
            let answer = ask(&format!("{films}/movie/{}/images", number(show)?), &[("include_image_language", "en,null")], Key::Bearer(key))?;
            let list = answer["backdrops"].as_array().ok_or(STRANGE)?;
            list.iter().filter_map(|one| picture(&Value::String(format!("https://image.tmdb.org/t/p/w780{}", one["file_path"].as_str()?)))).take(MOST_PICTURES).collect()
        }
        _ => Vec::new(),
    })
}

/// Asks for something small, to find out whether a new key works.
pub fn try_film_key(key: &str) -> Result<(), Trouble> {
    ask(&format!("{FILMS}/configuration"), &[], Key::Bearer(key)).map(|_| ())
}

// ---- Videos --------------------------------------------------------------

pub fn videos(sought: &str, key: &str) -> Result<Vec<Show>, Trouble> {
    videos_from(VIDEOS, sought, key)
}

fn videos_from(service: &str, sought: &str, key: &str) -> Result<Vec<Show>, Trouble> {
    let with = [("part", "snippet"), ("type", "video"), ("maxResults", "12"), ("safeSearch", "moderate"), ("regionCode", "GB"), ("relevanceLanguage", "en"), ("q", sought)];
    let answer = ask(&format!("{service}/search"), &with, Key::Google(key)).map_err(|why| if why == REFUSED { "YouTube did not accept the key, or it has been used as often as is allowed today." } else { why })?;
    Ok(answer["items"].as_array().ok_or(STRANGE)?.iter().filter_map(video).collect())
}

fn video(one: &Value) -> Option<Show> {
    let id = one["id"]["videoId"].as_str().filter(|id| id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)))?;
    let about = &one["snippet"];
    let name = words(&about["title"], 150);
    (!name.is_empty()).then(|| Show {
        source: Source::Video,
        id: id.to_owned(),
        name,
        year: year(&about["publishedAt"]),
        about: words(&about["description"], 600),
        channel: words(&about["channelTitle"], 80),
        picture: picture(&about["thumbnails"]["medium"]["url"]),
        large: picture(&about["thumbnails"]["high"]["url"]),
        page: Some((Service::YouTube, format!("https://www.youtube.com/watch?v={id}"))),
        ..Show::default()
    })
}

pub fn try_video_key(key: &str) -> Result<(), Trouble> {
    ask(&format!("{VIDEOS}/i18nRegions"), &[("part", "snippet")], Key::Google(key)).map(|_| ())
}

// ---- One episode ---------------------------------------------------------

/// The page for one episode on iPlayer, or for its series when that is all there
/// is. Asks for the programme's own page, as a browser would when it is opened.
pub fn episode_page(programme: &str, season: u32, episode: u32) -> Option<Found> {
    let (Service::Iplayer, address) = own_page(programme)? else { return None };
    let pid = address.strip_prefix("https://www.bbc.co.uk/iplayer/episodes/")?;
    let read = |address: &str| {
        // The BBC moves people on to the same address with the name at its end.
        let answer = agent(3).get(address).call().inspect_err(log::because("looking for an episode")).ok()?;
        (answer.status() == 200).then(|| body(answer).ok()).flatten()
    };
    follow(pid, season, episode, &address, read)
}

fn follow(pid: &str, season: u32, episode: u32, first: &str, read: impl Fn(&str) -> Option<String>) -> Option<Found> {
    let found = on_iplayer(&read(first)?, pid, season, episode)?;
    let Found::Series(page) = &found else { return Some(found) };
    let inside = read(page).and_then(|text| on_iplayer(&text, pid, season, episode));
    Some(inside.filter(|inside| matches!(inside, Found::Episode(_))).unwrap_or(found))
}

/// One picture, as it came. The caller finds out whether it is one.
pub fn fetch_picture(address: &str) -> Option<Vec<u8>> {
    if !is_picture(address) {
        return None;
    }
    let mut answer = agent(0).get(address).call().ok()?;
    let mut bytes = Vec::new();
    (answer.status() == 200).then_some(())?;
    answer.body_mut().as_reader().take(6_000_000).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The day something was shown, such as "4 March 2019".
pub fn day_said(date: NaiveDate) -> String {
    format!("{} {}", date.day(), date.format("%B %Y"))
}

/// Whether the lists of programmes answer from this computer, for `--check-watch`.
/// It asks about one well-known programme, and never about the user.
pub fn reachable() -> Vec<(&'static str, Result<String, Trouble>)> {
    let found = programmes("call the midwife").and_then(|found| found.into_iter().find(|show| show.name == "Call the Midwife").ok_or("It does not know the programme."));
    let show = match found {
        Ok(show) => show,
        Err(why) => return vec![("Programmes", Err(why))],
    };
    let picture = show.picture.as_deref().and_then(fetch_picture).map(|bytes| format!("{} bytes", bytes.len())).ok_or("No picture came.");
    let page = show.page.as_ref().ok_or("Its page on iPlayer is not known.");
    let episode = page.and_then(|(_, address)| episode_page(address, 3, 2).ok_or("iPlayer does not say where series 3, episode 2 is. It may not be there now."));
    vec![
        ("Programmes", Ok(show.line())),
        ("Its picture", picture),
        ("Its episodes", episodes(&show).map(|all| format!("{} of them", all.len()))),
        ("More pictures", pictures(&show, None).map(|all| format!("{} of them", all.len()))),
        ("One episode", episode.map(|found| match found {
            Found::Episode(address) => address,
            Found::Series(address) => format!("only its series, {address}"),
        })),
        ("On today", today(chrono::Local::now().date_naive()).map(|all| format!("{} programmes", all.len()))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener, sync::mpsc, thread};

    /// Answers each question in turn, and tells what was asked.
    fn stand_in(answers: Vec<(u16, String)>) -> (String, mpsc::Receiver<String>) {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", door.local_addr().unwrap());
        let (tell, asked) = mpsc::channel();
        thread::spawn(move || {
            for (status, text) in answers {
                let (mut line, _) = door.accept().unwrap();
                let mut said = Vec::new();
                let mut piece = [0; 2048];
                while !said.windows(4).any(|end| end == b"\r\n\r\n") {
                    let count = line.read(&mut piece).unwrap();
                    said.extend_from_slice(&piece[..count]);
                }
                tell.send(String::from_utf8_lossy(&said).into_owned()).unwrap();
                write!(line, "HTTP/1.1 {status} x\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}", text.len()).unwrap();
            }
        });
        (address, asked)
    }

    // In the shape that the pages about each service describe.
    const MIDWIFE: &str = r#"{"id":1,"name":"Call the Midwife","type":"Scripted","genres":["Drama","Medical"],"premiered":"2012-01-15","officialSite":"http://www.bbc.co.uk/programmes/p0118t80","network":{"name":"BBC One"},"webChannel":null,
        "image":{"medium":"http://static.tvmaze.com/uploads/images/medium_portrait/1.jpg","original":"https://evil.com/1.jpg"},"summary":"<p>Nurses in <b>Poplar</b> &amp; around.</p>"}"#;

    #[test]
    fn programmes_are_read_and_nothing_else_is_believed() {
        let odd = r#"{"show":{"id":"x"}},{"show":{"id":2,"name":""}},{"show":{"id":3,"name":"No","genres":["Adult"]}},{}"#;
        let (service, asked) = stand_in(vec![(200, format!(r#"[{{"score":1,"show":{MIDWIFE}}},{odd}]"#))]);
        let found = programmes_from(&service, "call the & midwife").unwrap();
        let said = asked.recv().unwrap();
        assert!(said.starts_with("GET /search/shows?q=call%20the%20%26%20midwife ") && !said.contains("Hugo"), "{said}");
        assert_eq!(found.len(), 1);
        let show = &found[0];
        assert_eq!((show.name.as_str(), show.year, show.channel.as_str(), show.about.as_str()), ("Call the Midwife", Some(2012), "BBC One", "Nurses in Poplar & around."));
        assert_eq!(show.page, Some((Service::Iplayer, "https://www.bbc.co.uk/iplayer/episodes/p0118t80".into())));
        assert_eq!((show.picture.as_deref(), show.large.as_deref()), (Some("https://static.tvmaze.com/uploads/images/medium_portrait/1.jpg"), None));
        assert_eq!(show.line(), "2012, Drama, BBC One");
    }

    #[test]
    fn todays_programmes_are_each_there_once_and_without_the_news() {
        let news = MIDWIFE.replace("Scripted", "News").replace(r#""id":1"#, r#""id":9"#);
        let (service, asked) = stand_in(vec![(200, format!(r#"[{{"show":{MIDWIFE}}},{{"show":{MIDWIFE}}},{{"show":{news}}}]"#))]);
        let found = today_from(&service, NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()).unwrap();
        assert!(asked.recv().unwrap().starts_with("GET /schedule?country=GB&date=2026-12-28 "));
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn episodes_come_in_order_and_specials_are_left_out() {
        let list = r#"[{"season":2,"number":1,"name":"B","airdate":"2013-01-20"},{"season":1,"number":null,"name":"Special"},{"season":1,"number":2,"name":"A","airdate":"","summary":null}]"#;
        let (service, _asked) = stand_in(vec![(200, list.into())]);
        let show = Show { id: "1".into(), ..Show::default() };
        let found = episodes_from(&service, &show).unwrap();
        assert_eq!(found.iter().map(|one| (one.season, one.number, one.shown.is_some())).collect::<Vec<_>>(), [(1, 2, false), (2, 1, true)]);
        // Something that is not a number never becomes part of an address.
        assert!(episodes_from(&service, &Show { id: "../x".into(), ..Show::default() }).is_err());
    }

    #[test]
    fn films_and_where_they_are() {
        let list = r#"{"results":[{"id":7,"title":"Paddington","release_date":"2014-11-24","overview":"A bear.","poster_path":"/a.jpg","backdrop_path":null,"adult":false},{"id":8,"title":"No","adult":true}]}"#;
        let on = r#"{"results":{"GB":{"flatrate":[{"provider_name":"Netflix"},{"provider_name":"Netflix Standard with Ads"},{"provider_name":"Some Other"}],"ads":[{"provider_name":"ITVX"}],"rent":[{"provider_name":"Disney Plus"}]}}}"#;
        let (service, asked) = stand_in(vec![(200, list.into()), (200, on.into()), (401, "{}".into())]);
        let found = films_from(&service, "paddington", "secret").unwrap();
        assert!(asked.recv().unwrap().to_lowercase().contains("authorization: bearer secret"));
        assert_eq!((found.len(), found[0].line().as_str(), found[0].picture.as_deref()), (1, "Film, 2014", Some("https://image.tmdb.org/t/p/w342/a.jpg")));
        // Only what it costs nothing more to see.
        assert_eq!(film_is_on_from(&service, &found[0], "secret").unwrap(), [Service::Netflix, Service::Itvx]);
        assert_eq!(films_from(&service, "x", "bad"), Err(REFUSED));
    }

    #[test]
    fn videos_are_read_and_the_key_is_never_in_the_address() {
        let list = r#"{"items":[{"id":{"videoId":"abcdefghi-_"},"snippet":{"title":"Knit a hat &amp; scarf","channelTitle":"Wool","publishedAt":"2020-01-01T00:00:00Z","thumbnails":{"medium":{"url":"https://i.ytimg.com/vi/a/m.jpg"}}}},{"id":{"videoId":"bad/../id"},"snippet":{"title":"x"}}]}"#;
        let (service, asked) = stand_in(vec![(200, list.into())]);
        let found = videos_from(&service, "knitting", "secret").unwrap();
        let said = asked.recv().unwrap();
        assert!(!said.lines().next().unwrap().contains("secret") && said.contains("x-goog-api-key: secret"), "{said}");
        assert_eq!((found.len(), found[0].name.as_str()), (1, "Knit a hat & scarf"));
        assert_eq!(found[0].page.as_ref().unwrap().1, "https://www.youtube.com/watch?v=abcdefghi-_");
    }

    #[test]
    fn an_episode_in_another_series_is_followed_to_its_own_page() {
        let first = r#"<a href="?seriesId=p0118t7d"><b>Series 12</b></a>"#;
        let second = r#""/iplayer/episode/m001h2x4/vera-series-12-episode-3""#;
        let read = |address: &str| Some(if address.contains("seriesId") { second } else { first }.to_owned());
        let page = "https://www.bbc.co.uk/iplayer/episodes/p0118t80";
        assert_eq!(follow("p0118t80", 12, 3, page, read), Some(Found::Episode("https://www.bbc.co.uk/iplayer/episode/m001h2x4".into())));
        assert_eq!(follow("p0118t80", 12, 4, page, read), Some(Found::Series(format!("{page}?seriesId=p0118t7d"))));
        assert_eq!(follow("p0118t80", 1, 4, page, read), None);
        assert_eq!(episode_page("https://evil.com/", 1, 1), None);
        assert_eq!(fetch_picture("https://evil.com/a.jpg"), None);
    }
}
