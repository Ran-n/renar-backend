/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:44:38.128258
+ Revised: 	2026/12/26 01:26:08.782364
*/

//! What an import may do to titles and authors, which are everybody's.

use serde_json::json;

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
