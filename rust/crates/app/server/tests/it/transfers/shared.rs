/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:44:38.128258
+ Revised: 	2026/12/26 01:26:08.782364
*/

//! What an import may do to titles and authors, which are everybody's.

use serde_json::{Value, json};

use super::tv_time::{series, table, tv_time};
use super::{PLAIN, import, renar, server};

/// An author's row is everybody's and takes the name that comes with its id: an id from a file
/// would let the file rename the author.
#[tokio::test]
async fn a_file_renames_no_author() {
    let known = "INSERT INTO authors (name, openlibrary_author_id)
        VALUES ('Jane Austen', 'OL21594A');";
    let server = server(known).await;
    let book = |title: &str| {
        json!({"source": "books", "ref": null, "title": title, "status": "watching",
            "authors": [{"source": "authors", "ref": "OL21594A", "name": "Somebody Else"}]})
    };
    let file = renar(&json!({"library": [book("Mine")], "comments": [book("Another")]}));
    import(&server, PLAIN, &file).await;
    let schema = server.stop().await;
    let authors = "SELECT concat_ws(' ', openlibrary_author_id, name) FROM authors ORDER BY id";
    let kept = ["OL21594A Jane Austen", "Somebody Else"];
    assert_eq!(schema.lines(authors).await, kept);
    schema.remove().await;
}

const FUTURE: &str = "SELECT count(*) || ' ' || bool_and(created_at <= now()) FROM comments";

/// A comment dated in the years to come would stay above everybody's until then.
#[tokio::test]
async fn no_comment_is_from_the_future() {
    let server = server("").await;
    let of = |id: i32, parent: Value| {
        json!({"id": id, "parent_id": parent, "source": "films", "ref": null, "title": "Heat",
            "text": format!("number {id}"), "created_at": "2999-01-01T00:00:00Z"})
    };
    let file = renar(&json!({"comments": [of(1, Value::Null), of(2, json!(1))]}));
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done, json!({"comments": 2}));
    assert_eq!(import(&server, PLAIN, &file).await, json!({}));
    assert_eq!(server.schema.lines(FUTURE).await, ["2 true"]);
    let file = tv_time(&[
        series(&["100,Dark,0"]),
        table(
            "show_comment",
            &[
                "id,parent_comment_id,tv_show_id,comment,created_at",
                "1,,100,first,2999-01-01 00:00:00",
                "2,1,100,second,2999-01-01 00:00:00",
            ],
        ),
    ]);
    let done = import(&server, PLAIN, &file).await;
    assert_eq!(done["comments"], json!(2), "{done}");
    let again = import(&server, PLAIN, &file).await;
    assert_eq!(again["comments"], Value::Null, "{again}");
    let schema = server.stop().await;
    assert_eq!(schema.lines(FUTURE).await, ["4 true"]);
    schema.remove().await;
}
