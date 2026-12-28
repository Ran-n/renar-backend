/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:51.126631
+ Revised: 	2026/12/28 04:43:52.179023
*/

//! Which route answers a request.
//!
//! The rules are Starlette's, the Python server's router: the first route that fits wins, a
//! route with another method is a 405 naming that method, and a path that only differs by the
//! slash at its end is sent to the right one.

use std::future::Future;
use std::pin::Pin;

use axum::http::Method;

use crate::body_limit::{LongBodies, MaySend};
use crate::{Answer, Asked, Call};

type Run = Box<dyn Fn(Call) -> Pin<Box<dyn Future<Output = Answer> + Send>> + Send + Sync>;

/// Where the routes of the panel say they are.
const PANEL: &str = "/admin";

/// A route: what it answers to, and how.
pub struct Route {
    pub(crate) method: Method,
    pub(crate) template: &'static str,
    pub(crate) run: Run,
    pub(crate) long_bodies: Option<LongBodies>,
}

impl Route {
    /// A route for `method` at `template`, where `{name}` stands for any one part of the path.
    pub fn new<R, F>(method: Method, template: &'static str, run: R) -> Self
    where
        R: Fn(Call) -> F + Send + Sync + 'static,
        F: Future<Output = Answer> + Send + 'static,
    {
        Self {
            method,
            template,
            run: Box::new(move |call| Box::pin(run(call))),
            long_bodies: None,
        }
    }

    /// The same, taking a file of up to `most` bytes from whoever `may` send it, for a route that
    /// asks the database who that is and then writes it to the disk as it comes. Everybody else,
    /// and every other route, gets the ordinary limit of 1 MB.
    #[must_use]
    pub const fn long_bodies(mut self, most: usize, may: MaySend) -> Self {
        self.long_bodies = Some(LongBodies::File { most, may });
        self
    }

    /// The same, taking bodies of up to 20 MB with pictures in them from whoever is signed in. They
    /// are read into memory, where there is room for a few: the next is told to come back.
    #[must_use]
    pub const fn with_pictures(mut self) -> Self {
        self.long_bodies = Some(LongBodies::Pictures);
        self
    }

    /// Whether the path is one of this route's.
    fn fits(&self, path: &str) -> bool {
        let (mut parts, mut wanted) = (path.split('/'), self.template.split('/'));
        loop {
            match (parts.next(), wanted.next()) {
                (None, None) => return true,
                (Some(part), Some(wanted)) if fits_part(part, wanted) => {}
                _ => return false,
            }
        }
    }
}

fn fits_part(part: &str, wanted: &str) -> bool {
    let is_variable = wanted.starts_with('{') && wanted.ends_with('}');
    part == wanted || (is_variable && !part.is_empty())
}

/// What the routes make of a request.
pub(crate) enum Found<'a> {
    /// This one answers.
    Route(&'a Route),
    /// This one would, asked with its own method.
    OtherMethod(&'a Route),
    /// The path of a route but for the slash at its end.
    Slash(String),
    /// There is no such path.
    Nothing,
}

/// Every route, in the order they are tried.
pub struct Routes(Vec<Route>);

impl Routes {
    /// Routes to be tried in this order.
    #[must_use]
    pub const fn new(routes: Vec<Route>) -> Self {
        Self(routes)
    }

    /// The same with the panel somewhere else than `/admin`, where its routes say they are. The
    /// new templates are kept for ever: a server makes them once, when it starts.
    pub(crate) fn with_panel_at(mut self, root: &str) -> Self {
        for route in self.0.iter_mut().filter(|_| root != PANEL) {
            let rest = route.template.strip_prefix(PANEL);
            if let Some(rest) = rest.filter(|rest| rest.is_empty() || rest.starts_with('/')) {
                route.template = Box::leak(format!("{root}{rest}").into_boxed_str());
            }
        }
        self
    }

    /// The routes nobody can reach, because one before them has the same method and fits their
    /// path: there should be none.
    #[must_use]
    pub fn hidden(&self) -> Vec<&'static str> {
        let is_hidden = |(place, route): &(usize, &Route)| {
            let mut before = self.0[..*place].iter();
            before.any(|other| other.method == route.method && other.fits(route.template))
        };
        let hidden = self.0.iter().enumerate().filter(is_hidden);
        hidden.map(|(_, route)| route.template).collect()
    }

    /// Whether any route has this path, whatever its method.
    pub(crate) fn knows(&self, path: &str) -> bool {
        self.0.iter().any(|route| route.fits(path))
    }

    pub(crate) fn find(&self, asked: &Asked) -> Found<'_> {
        let mut fitting = self
            .0
            .iter()
            .filter(|route| route.fits(&asked.path))
            .peekable();
        if let Some(first) = fitting.peek().copied() {
            let route = fitting.find(|route| route.method == asked.method);
            return route.map_or(Found::OtherMethod(first), Found::Route);
        }
        let other = match asked.path.trim_end_matches('/') {
            whole if whole.len() == asked.path.len() => format!("{whole}/"),
            shorter => shorter.to_owned(),
        };
        if asked.path != "/" && self.knows(&other) {
            Found::Slash(other)
        } else {
            Found::Nothing
        }
    }
}

/// A path or address with the characters that can't be in one percent-encoded.
pub(crate) fn quoted(text: &str) -> String {
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
    const KEPT: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'_')
        .remove(b'.')
        .remove(b'-')
        .remove(b'~')
        .remove(b':')
        .remove(b'/')
        .remove(b'%')
        .remove(b'#')
        .remove(b'?')
        .remove(b'=')
        .remove(b'@')
        .remove(b'[')
        .remove(b']')
        .remove(b'!')
        .remove(b'$')
        .remove(b'&')
        .remove(b'\'')
        .remove(b'(')
        .remove(b')')
        .remove(b'*')
        .remove(b'+')
        .remove(b',')
        .remove(b';');
    utf8_percent_encode(text, KEPT).to_string()
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use axum::http::{HeaderMap, Uri};

    use super::*;

    fn found(method: Method, path: &str) -> String {
        let route = |method, template| {
            Route::new(method, template, async |_| {
                Err(crate::ApiError::Crash(String::new()))
            })
        };
        let routes = Routes::new(vec![
            route(Method::GET, "/"),
            route(Method::GET, "/lists/mine"),
            route(Method::GET, "/lists/{id}"),
            route(Method::PUT, "/lists/{id}"),
            route(Method::GET, "/lists/{id}/items/"),
        ]);
        let uri: Uri = path.parse().expect("a path");
        let socket = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
        match routes.find(&Asked::new((method, &uri, HeaderMap::new()), socket)) {
            Found::Route(route) => format!("{} {}", route.method, route.template),
            Found::OtherMethod(route) => format!("not {} {}", route.method, route.template),
            Found::Slash(path) => format!("to {path}"),
            Found::Nothing => "nothing".to_owned(),
        }
    }

    #[test]
    fn the_first_route_that_fits_answers() {
        let get = |path| found(Method::GET, path);
        assert_eq!(get("/lists/mine?x=/"), "GET /lists/mine");
        assert_eq!(get("/lists/7"), "GET /lists/{id}");
        assert_eq!(found(Method::PUT, "/lists/mine"), "PUT /lists/{id}");
        assert_eq!(found(Method::DELETE, "/lists/7"), "not GET /lists/{id}");
        assert_eq!(get("/lists/7/items"), "to /lists/7/items/");
        assert_eq!(get("/lists/7//"), "to /lists/7");
        assert_eq!(
            [get("/lists"), get("//"), get("/lists//items/")],
            ["nothing", "nothing", "nothing"]
        );
    }

    #[test]
    fn a_route_behind_a_wider_one_is_hidden() {
        let route = |template| {
            Route::new(Method::GET, template, async |_| {
                Err(crate::ApiError::Crash(String::new()))
            })
        };
        let routes = ["/lists/{id}", "/lists/mine", "/lists/{id}/items"].map(route);
        assert_eq!(Routes::new(routes.into()).hidden(), ["/lists/mine"]);
    }

    #[test]
    fn the_panel_can_be_moved() {
        let route = |template| {
            Route::new(Method::GET, template, async |_| {
                Err(crate::ApiError::Crash(String::new()))
            })
        };
        let routes = ["/admin", "/admin/users/{id}", "/administer", "/lists"].map(route);
        let moved = Routes::new(routes.into()).with_panel_at("/a/panel");
        let templates: Vec<_> = moved.0.iter().map(|route| route.template).collect();
        let expected = ["/a/panel", "/a/panel/users/{id}", "/administer", "/lists"];
        assert_eq!(templates, expected);
        assert!(moved.knows("/a/panel/users/7") && !moved.knows("/admin"));
    }

    #[test]
    fn an_address_keeps_its_own_signs_only() {
        assert_eq!(
            quoted("http://a/é b\"%20?x=1&y"),
            "http://a/%C3%A9%20b%22%20?x=1&y"
        );
    }
}
