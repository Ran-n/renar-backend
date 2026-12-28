/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:41:29.881056
+ Revised: 	2026/12/28 04:41:29.881056
*/

//! Deleting an account while others go on with what hangs from it.

use crate::{done, made, until_one_waits_for};

const TALK: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now() FROM generate_series(1, 3) AS n;
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'Larkhollow', now(), now());
    INSERT INTO comments (id, user_id, title_id, parent_id, text, created_at)
        VALUES (11, 1, 1, NULL, 'one', now()), (12, 1, NULL, 11, 'more', now()), (13, 1, 1, NULL, 'apart', now());";

#[tokio::test]
async fn an_answer_written_while_its_account_goes_stays() {
    let (schema, database) = made().await;
    schema.run(TALK).await;
    let answer = "BEGIN; INSERT INTO comments (id, user_id, parent_id, text, created_at)
        VALUES (21, 2, 12, 'an answer', now())";
    let mut answering = schema.stay(answer).await;
    let mut work = database.begin().await.expect("a transaction");
    let (removed, ()) = tokio::join!(work.remove_account(1), async {
        until_one_waits_for(&schema, "comments").await;
        answering.run("COMMIT").await;
    });
    removed.expect("it goes");
    work.commit().await.expect("it is kept");
    let left = "SELECT concat_ws(' ', id, user_id, text) FROM comments ORDER BY id";
    assert_eq!(
        schema.lines(left).await,
        ["11 ", "12 ", "21 2 an answer"],
        "what it answers is a placeholder"
    );
    done((schema, database)).await;
}
