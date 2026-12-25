/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:27:59.650772
+ Revised: 	2026/12/25 16:38:31.973193
*/

//! The pages of a long list: `limit` and `offset` in the query, and the size of the page in the
//! answer's `X-Page-Size`. A list shorter than that is the last page.

use axum::http::{HeaderName, HeaderValue};
use axum::response::Response;

use crate::{Fields, Whole};

const HEADER: HeaderName = HeaderName::from_static("x-page-size");
const USUAL: i64 = 60;
const LARGEST: i64 = 500;

/// See the module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    /// How many there are at most.
    pub limit: i64,
    /// How many come before it.
    pub offset: i64,
}

impl Page {
    /// The page a query asks for. Whoever says no size gets the usual one, never the whole list.
    pub fn read(query: &mut Fields) -> Self {
        Self {
            limit: query.or("limit", &Whole::between(1, LARGEST), USUAL),
            offset: query.or("offset", &Whole::from(0), 0),
        }
    }

    /// Says its size in the answer.
    #[must_use]
    pub fn told(self, mut response: Response) -> Response {
        let size = HeaderValue::from(self.limit);
        response.headers_mut().insert(HEADER, size);
        response
    }
}

#[cfg(test)]
mod tests {
    use super::Page;
    use crate::Fields;

    #[test]
    fn a_page_has_a_usual_size_and_a_largest() {
        let read = |given: &[(&str, &str)]| {
            let given = given
                .iter()
                .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()));
            let mut query = Fields::of_texts("query", given);
            let page = Page::read(&mut query);
            query.finish().ok().map(|()| (page.limit, page.offset))
        };
        assert_eq!(read(&[]), Some((60, 0)));
        assert_eq!(read(&[("limit", "500"), ("offset", "7")]), Some((500, 7)));
        assert_eq!(read(&[("limit", "501")]), None);
        assert_eq!(read(&[("offset", "-1")]), None);
    }
}
