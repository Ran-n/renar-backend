/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 05:43:48.575750
+ Revised: 	2026/12/28 00:01:06.205490
*/

//! `GET /t/{title_id}`: a title's page for someone without Renar, which the links that readers share lead to. It says
//! what the title is and where to get the app, and nothing of who shared it. A chat reads its preview from it.
//!
//! Anyone may ask, and a page can make the catalogue be asked. So an address has so many pages an hour.

mod words;

use axum::http::header::{ACCEPT_LANGUAGE, CACHE_CONTROL, HOST, VARY};
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use renar_api_shared::{Answer, ApiError, App, Call, escaped, filled, not_kept, plain};
use renar_model_titles::Kind;
use renar_platform_database::Title;

use crate::asking::{number, title};
use crate::details::facts;
use crate::images::Fetches;
use words::{Words, preferred};

const PAGE: &str = include_str!("public/title.html");
const MISSING: &str = include_str!("public/missing.html");
const APP: &str = "https://github.com/Ran-n/renar-frontend/releases/latest";
/// TMDB asks for these words wherever its data is shown.
const TMDB: &str = "This product uses the TMDB API but is not endorsed or certified by TMDB.";
const OPEN_LIBRARY: &str = "Open Library";
/// How many pages an address may open in an hour. Many people can share one behind a phone company's.
const MOST_AN_HOUR: usize = 600;
const MOST_ADDRESSES: usize = 10_000;
/// What an address that had its share is told to wait, in seconds.
const COME_BACK: i64 = 600;
/// A page may be kept this long on the way; its language is the reader's own.
const FOR_AN_HOUR: HeaderValue = HeaderValue::from_static("public, max-age=3600");

/// What a catalogue that can't be asked is answered with: it is away, or this server has no key.
const AWAY: [StatusCode; 2] = [StatusCode::BAD_GATEWAY, StatusCode::SERVICE_UNAVAILABLE];

/// Who opened how many pages.
struct Opened(Fetches);

impl Default for Opened {
    fn default() -> Self {
        Self(Fetches::new((MOST_AN_HOUR, 0), MOST_ADDRESSES))
    }
}

/// What the page says of a title.
#[derive(Default)]
struct Told {
    name: String,
    year: Option<i32>,
    overview: Option<String>,
    has_poster: bool,
    /// Whether the catalogue would say more once it can be asked again.
    is_for_now: bool,
}

impl Told {
    /// Only the stored name.
    fn name_of(title: &Title) -> Self {
        Self {
            name: title.title.clone(),
            ..Self::default()
        }
    }
}

/// What the catalogue says, or only the stored name when it can't be asked now. A title that no
/// catalogue has is refused: someone typed it, and what they typed is theirs alone.
async fn told(app: &App, title: &Title, language: &str) -> Result<Told, ApiError> {
    match facts(app, title, language).await {
        Ok((listed, _)) => Ok(Told {
            name: listed.title,
            year: listed.year,
            overview: listed.overview,
            has_poster: listed.poster_url.is_some(),
            is_for_now: false,
        }),
        Err(ApiError::Refused(status, why)) if AWAY.contains(&status) => {
            tracing::warn!("the page of title {} has only its name: {why}", title.id);
            Ok(Told {
                is_for_now: true,
                ..Told::name_of(title)
            })
        }
        Err(error) => Err(error),
    }
}

/// See the module.
pub async fn title_page(call: Call) -> Answer {
    let asked = call.asked.header(ACCEPT_LANGUAGE).unwrap_or_default();
    let words = Words::of(preferred(&asked));
    let mut path = call.path();
    let id = number(&mut path, "title_id", 1);
    if path.finish().is_err() {
        return Ok(missing(words));
    }
    let address = call.app.client_ip(&call.asked);
    if !call.app.memory::<Opened>().0.take(&address) {
        return Err(ApiError::Throttled("Too many pages", COME_BACK));
    }
    let shown = async {
        let title = title(&call.app, id).await?;
        let told = told(&call.app, &title, words.language).await?;
        Ok::<_, ApiError>((title, told))
    };
    match shown.await {
        Ok((title, told)) => {
            let page = whole(&host(&call), (&title, &told), words);
            let page = plain(StatusCode::OK, "text/html; charset=utf-8", page);
            Ok(if told.is_for_now {
                not_kept(page)
            } else {
                kept(page)
            })
        }
        Err(ApiError::Refused(StatusCode::NOT_FOUND, _)) => Ok(missing(words)),
        Err(error) => Err(error),
    }
}

/// The name the page was opened under, which its poster's address needs: a chat takes only whole ones.
fn host(call: &Call) -> String {
    let scheme = call.app.request_scheme(&call.asked);
    let host = call.asked.header(HOST).unwrap_or_default();
    format!("{scheme}://{host}")
}

fn whole(server: &str, (title, told): (&Title, &Told), words: &Words) -> String {
    let name = told.year.map_or_else(
        || told.name.clone(),
        |year| format!("{} ({year})", told.name),
    );
    let (kind, source) = match title.kind {
        Kind::Film => (words.film, TMDB),
        Kind::Series => (words.series, TMDB),
        Kind::Book => (words.book, OPEN_LIBRARY),
    };
    let poster = format!("{server}/images/titles/{}/poster?size=w500", title.id);
    let poster = escaped(&poster);
    let about = told.overview.as_deref().unwrap_or(words.about);
    let picture = if told.has_poster {
        [
            format!("<meta property=\"og:image\" content=\"{poster}\">"),
            format!("<img src=\"{poster}\" alt=\"\">"),
        ]
    } else {
        [String::new(), String::new()]
    };
    let values = [
        ("language", words.language),
        ("name", &escaped(&name)),
        ("kind", kind),
        ("overview", &escaped(about)),
        ("preview", &picture[0]),
        ("poster", &picture[1]),
        ("app", APP),
        ("get", words.get),
        ("about", &escaped(words.about)),
        ("source", source),
    ];
    filled(PAGE, &values)
}

fn kept(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, FOR_AN_HOUR);
    headers.insert(VARY, HeaderValue::from_static("Accept-Language"));
    response
}

fn missing(words: &Words) -> Response {
    let values = [
        ("language", words.language),
        ("missing", words.missing),
        ("app", APP),
        ("get", words.get),
        ("about", &escaped(words.about)),
    ];
    let html = filled(MISSING, &values);
    plain(StatusCode::NOT_FOUND, "text/html; charset=utf-8", html)
}
