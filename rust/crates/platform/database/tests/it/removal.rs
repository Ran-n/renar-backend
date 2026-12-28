/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 04:41:29.881056
+ Revised: 	2026/12/28 08:29:15.202989
*/

//! Deleting an account while others go on with what hangs from it.

use crate::{done, made, until_one_waits_for, until_so_many_wait_for};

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

/// Two placeholders over the only comment left, and somebody's of the same thread that is held.
const BENEATH: &str = "INSERT INTO comments (id, user_id, title_id, parent_id, text, created_at)
        VALUES (31, NULL, 1, NULL, '', now()), (32, NULL, NULL, 31, '', now()),
            (33, 2, NULL, 32, 'the last', now());";

/// The last reply takes the placeholders above it along, from below; whoever deletes the thread starts
/// above. Both wait for a comment in the middle, so each would have had what the other wants next.
#[tokio::test]
async fn a_reply_and_its_whole_thread_deleted_at_once_dont_block_each_other() {
    let (schema, database) = made().await;
    schema.run(TALK).await;
    schema.run(BENEATH).await;
    let hold = "BEGIN; SELECT FROM comments WHERE id = 32 FOR UPDATE";
    let mut holding = schema.stay(hold).await;
    let delete = async |id| {
        let mut work = database.begin().await?;
        work.delete_comment(id).await?;
        work.commit().await
    };
    let (last, whole, ()) = tokio::join!(delete(33), delete(31), async {
        until_so_many_wait_for(&schema, "comments", 2).await;
        holding.run("COMMIT").await;
    });
    assert_eq!((last, whole), (Ok(()), Ok(())));
    let left = "SELECT id::text FROM comments ORDER BY id";
    assert_eq!(schema.lines(left).await, ["11", "12", "13"]);
    done((schema, database)).await;
}
