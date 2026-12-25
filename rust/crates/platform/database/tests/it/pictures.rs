/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 20:01:07.157507
+ Revised: 	2026/12/25 20:36:58.636011
*/

use crate::{done, made};

const PICTURES: &str = "INSERT INTO images (id, hash, size_bytes, created_at)
    VALUES (1, 'aa', 1, now()), (2, 'bb', 1, now());
    INSERT INTO external_images (source, key, image_id) VALUES ('tmdb', 'a.jpg', 2)";
const LEFT: &str = "SELECT id::text FROM images ORDER BY id";

/// With the last connection of the pool: many who take a picture down at once must not wait for
/// each other's second one.
#[tokio::test]
async fn a_picture_goes_with_one_connection() {
    let (schema, database) = made().await;
    schema.run(PICTURES).await;
    let mut held = Vec::new();
    for _ in 0..14 {
        held.push(database.begin().await.expect("a connection"));
    }
    let gone = database.unhang_picture(1).await.expect("in time");
    let gone = gone.expect("it hangs nowhere");
    assert_eq!(gone.hash, "aa");
    gone.release().await.expect("it goes");
    for still_there in [1, 2] {
        let unhung = database.unhang_picture(still_there).await.expect("in time");
        assert!(unhung.is_none(), "{still_there}");
    }
    assert_eq!(schema.lines(LEFT).await, ["2"]);
    drop(held);
    done((schema, database)).await;
}
