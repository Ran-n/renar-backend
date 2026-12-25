/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:45:58.178190
+ Revised: 	2026/12/25 20:02:40.815483
*/

//! What an import of Renar's own asks the film catalogue about its titles.

use renar_fake_service::{Canned, FakeService};
use serde_json::json;

use super::{PLAIN, import, renar};
use crate::around::catalogues;
use crate::running::Running;

/// A title is one, however often a file names it: its catalogue is asked once, and what that says
/// counts for more than the file. Only its name stays as the file has it, as in the Python server.
#[tokio::test]
async fn a_title_named_all_over_a_file_is_asked_about_once() {
    let catalogue = FakeService::start(|asked| match asked.path.as_str() {
        "/movie/949" => Canned::json(
            200,
            &json!({"id": 949, "title": "Heat", "runtime": 170, "release_date": "1995-12-15"}),
        ),
        _ => Canned::json(404, &json!({})),
    });
    let catalogue = catalogue.await.expect("a service");
    let outside = catalogues((catalogue.address(), "http://127.0.0.1:9"));
    let server = Running::beside(outside, "").await;
    let title = json!({"source": "films", "ref": "949", "title": "Not its name", "year": 2001});
    let with = |field: &str, value: &str| {
        let mut row = title.clone();
        row[field] = json!(value);
        row
    };
    let file = renar(&json!({
        "library": [with("status", "watching")],
        "lists": [{"name": "Best", "items": [title]}, {"name": "Also", "items": [title]}],
        "comments": [with("text", "one"), with("text", "two")],
    }));
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["library_entries"], json!(1), "{done}");
    let asked = catalogue.received();
    let times = asked.iter().filter(|one| one.path == "/movie/949").count();
    assert_eq!(times, 1);
    let schema = server.stop().await;
    let kept = "SELECT concat_ws('|', title, year, runtime_minutes) FROM titles";
    assert_eq!(schema.lines(kept).await, ["Not its name|1995|170"]);
    schema.remove().await;
}
