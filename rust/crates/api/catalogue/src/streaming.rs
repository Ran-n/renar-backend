/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:57.647258
+ Revised: 	2026/12/25 16:38:30.681226
*/

//! The services someone may say they watched at.

use axum::http::header::HeaderName;
use axum::http::{HeaderValue, StatusCode};
use renar_api_shared::{Answer, Call, List, Text, json};
use renar_api_titles::services;
use renar_model_titles::{IMAGE_BASE, OWN_SERVICES, mark_of};
use renar_platform_database::StreamingService;
use serde::Serialize;

use crate::asking::asker;

const MOST_COUNTRIES: usize = 10;
const COUNTRY_PATTERN: &str = "^[A-Z]{2}$";
const LOGO_SIZE: &str = "w92";
/// Tells the app that the list isn't whole, so it asks again instead of keeping it.
const PARTIAL: HeaderName = HeaderName::from_static("x-catalog-partial");

/// A service. The order of the fields is part of the contract.
#[derive(Debug, Serialize)]
struct ServiceOut {
    id: i32,
    name: String,
    logo_url: Option<String>,
    own: Option<&'static str>,
}

fn is_country(text: &str) -> bool {
    text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn logo(path: Option<&str>) -> Option<String> {
    let path = path?.trim();
    (!path.is_empty()).then(|| format!("{IMAGE_BASE}/{LOGO_SIZE}{path}"))
}

/// The services, and after them the places that no catalogue lists.
fn listed(services: Vec<StreamingService>) -> Vec<ServiceOut> {
    let missing = OWN_SERVICES
        .iter()
        .filter(|own| !services.iter().any(|service| service.id == own.id))
        .map(|own| ServiceOut {
            id: own.id,
            name: own.name.to_owned(),
            logo_url: None,
            own: Some(own.mark),
        });
    let missing: Vec<ServiceOut> = missing.collect();
    let shown = services.into_iter().map(|service| ServiceOut {
        id: service.id,
        own: mark_of(service.id, &service.name),
        logo_url: logo(service.logo_path.as_deref()),
        name: service.name,
    });
    shown.chain(missing).collect()
}

/// `GET /streaming/providers`: in the catalogue's order, those of the countries asked for first.
/// The countries are used for this answer only and kept nowhere. While the catalogue is down, those
/// that someone named before.
pub async fn providers(call: Call) -> Answer {
    asker(&call).await?;
    let mut query = call.query_with_lists(&["country"]);
    let country = Text::any().like(COUNTRY_PATTERN, is_country);
    let countries = List::counted(country, (0, MOST_COUNTRIES));
    let countries = query.or("country", &countries, Vec::new());
    query.finish()?;
    let known = match services(&call.app).await {
        Ok(known) => known,
        Err(error) => {
            tracing::warn!("{error}: the stored services are given");
            let stored = call.app.database.begin().await?.stored_services().await?;
            let mut response = json(StatusCode::OK, &listed(stored))?;
            let partial = HeaderValue::from_static("1");
            response.headers_mut().insert(PARTIAL, partial);
            return Ok(response);
        }
    };
    let mut known = known.to_vec();
    known.sort_by_key(|service| service.place_in(&countries));
    let known = known.into_iter().map(|service| StreamingService {
        id: service.id,
        name: service.name,
        logo_path: service.logo_path,
    });
    json(StatusCode::OK, &listed(known.collect()))
}
