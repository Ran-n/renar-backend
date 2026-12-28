/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:01:51.500078
+ Revised: 	2026/12/28 00:58:01.363722
*/

//! Deleting an account with everything of its.
//!
//! Hardly anything falls with an account by itself, so each table is cleared here, in an order
//! that its references allow. What other people wrote stays: a comment of the account that
//! somebody else answered becomes a placeholder, without author or text.

use std::collections::{BTreeSet, HashMap};

use sqlx::FromRow;

use crate::{Result, Work};

/// Before the comments: what the account did to other people's things, and what it is told.
const ACTIVITY: [&str; 12] = [
    "DELETE FROM comment_likes WHERE user_id = $1",
    "DELETE FROM comment_reports WHERE user_id = $1",
    "DELETE FROM follows WHERE follower_id = $1 OR followed_id = $1",
    "DELETE FROM user_blocks WHERE blocker_id = $1 OR blocked_id = $1",
    "DELETE FROM user_reports WHERE reporter_id = $1 OR reported_user_id = $1",
    "DELETE FROM notifications WHERE user_id = $1",
    "DELETE FROM login_events WHERE user_id = $1",
    "DELETE FROM request_days WHERE user_id = $1",
    "DELETE FROM email_confirmation_codes WHERE user_id = $1",
    "DELETE FROM export_jobs WHERE user_id = $1",
    "DELETE FROM import_jobs WHERE user_id = $1",
    // Others may still use a code that it made.
    "UPDATE invite_codes SET created_by_user_id = NULL WHERE created_by_user_id = $1",
];

/// Then its badges, its lists, its reviews with what others made of them, and its library.
const OWN: [&str; 21] = [
    "DELETE FROM user_badges WHERE user_id = $1",
    "DELETE FROM user_streaks WHERE user_id = $1",
    "DELETE FROM list_items WHERE list_id IN (SELECT id FROM lists WHERE user_id = $1)",
    "DELETE FROM lists WHERE user_id = $1",
    "DELETE FROM review_likes WHERE user_id = $1",
    "DELETE FROM review_likes WHERE review_id IN (SELECT id FROM reviews WHERE user_id = $1)",
    "DELETE FROM review_reports WHERE reporter_id = $1",
    "DELETE FROM review_reports WHERE review_id IN (SELECT id FROM reviews WHERE user_id = $1)",
    "DELETE FROM reviews WHERE user_id = $1",
    "DELETE FROM review_whitelist WHERE user_id = $1",
    "DELETE FROM episode_custom_stills
        WHERE media_item_id IN (SELECT id FROM media_items WHERE user_id = $1)",
    "DELETE FROM notifications
        WHERE media_item_id IN (SELECT id FROM media_items WHERE user_id = $1)",
    "DELETE FROM watch_events
        WHERE media_item_id IN (SELECT id FROM media_items WHERE user_id = $1)",
    "DELETE FROM season_ratings
        WHERE media_item_id IN (SELECT id FROM media_items WHERE user_id = $1)",
    "DELETE FROM episode_watches
        WHERE media_item_id IN (SELECT id FROM media_items WHERE user_id = $1)",
    "DELETE FROM media_items WHERE user_id = $1",
    // The name can't be taken again for a while.
    "INSERT INTO released_usernames (username, username_key, released_at)
        SELECT username, username_key, now() FROM users WHERE id = $1",
    // Once the account is gone nothing else could end its measures.
    "UPDATE moderation_decisions SET measure_ended_at = now() WHERE user_id = $1
        AND measure_ended_at IS NULL
        AND action IN ('account_suspended', 'review_rights_withdrawn')",
    "DELETE FROM admin_accounts WHERE user_id = $1",
    // Last: every server adds to the totals of the routes, and they are held from here on.
    "DELETE FROM endpoint_stats WHERE user_id = $1",
    "DELETE FROM users WHERE id = $1",
];

#[derive(Debug, Clone, Copy, FromRow)]
struct Node {
    id: i32,
    parent_id: Option<i32>,
    user_id: Option<i32>,
}

/// The comments of an account, with every reply beneath them, by anyone.
struct Tree(HashMap<i32, Node>);

impl Tree {
    /// Those that stay: other people's, and whatever they hang from.
    fn kept(&self, user_id: i32) -> BTreeSet<i32> {
        let mut kept = BTreeSet::new();
        let others = self
            .0
            .values()
            .filter(|node| node.user_id.is_some_and(|author| author != user_id));
        for node in others {
            let mut above = Some(node);
            while let Some(node) = above.filter(|node| kept.insert(node.id)) {
                above = node.parent_id.and_then(|parent| self.0.get(&parent));
            }
        }
        kept
    }

    /// What was answered from here and isn't here: it may be a placeholder left empty.
    fn above(&self) -> BTreeSet<i32> {
        let parents = self.0.values().filter_map(|node| node.parent_id);
        parents
            .filter(|parent| !self.0.contains_key(parent))
            .collect()
    }
}

impl Work {
    /// Deletes an account and gives the pictures that were only its, whose files go once this is
    /// committed. Whether it may go is the caller's to check. It takes as long as it needs: with a
    /// limit, a very large library would never go.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn remove_account(&mut self, id: i32) -> Result<Vec<i32>> {
        self.take_time().await?;
        // Before anything of its: whoever writes something of an account holds it first too.
        let hold = sqlx::query("SELECT FROM users WHERE id = $1 FOR UPDATE").bind(id);
        hold.execute(&mut *self.0).await?;
        let pictures = self.pictures_of(id).await?;
        for statement in ACTIVITY {
            sqlx::query(statement)
                .bind(id)
                .execute(&mut *self.0)
                .await?;
        }
        self.remove_comments_of(id).await?;
        for statement in OWN {
            sqlx::query(statement)
                .bind(id)
                .execute(&mut *self.0)
                .await?;
        }
        Ok(pictures)
    }

    /// Its picture and banner, and those it hung on its library.
    async fn pictures_of(&mut self, id: i32) -> Result<Vec<i32>> {
        let find = "SELECT avatar_id FROM users WHERE id = $1 AND avatar_id IS NOT NULL
            UNION SELECT background_id FROM users WHERE id = $1 AND background_id IS NOT NULL
            UNION SELECT custom_poster_image_id FROM media_items
                WHERE user_id = $1 AND custom_poster_image_id IS NOT NULL
            UNION SELECT custom_backdrop_image_id FROM media_items
                WHERE user_id = $1 AND custom_backdrop_image_id IS NOT NULL
            UNION SELECT still_image_id FROM episode_custom_stills
                JOIN media_items ON media_items.id = media_item_id WHERE user_id = $1";
        let find = sqlx::query_scalar(find).bind(id);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    async fn comment_tree(&mut self, user_id: i32) -> Result<Tree> {
        let find = "WITH RECURSIVE tree AS (
                SELECT id FROM comments WHERE user_id = $1
                UNION
                SELECT reply.id FROM comments reply JOIN tree ON reply.parent_id = tree.id
            )
            SELECT id, parent_id, user_id FROM comments WHERE id IN (SELECT id FROM tree)";
        let find = sqlx::query_as::<_, Node>(find).bind(user_id);
        let nodes = find.fetch_all(&mut *self.0).await?;
        Ok(Tree(
            nodes.into_iter().map(|node| (node.id, node)).collect(),
        ))
    }

    async fn remove_comments_of(&mut self, user_id: i32) -> Result<()> {
        let tree = self.comment_tree(user_id).await?;
        let kept = tree.kept(user_id);
        let is_own = |id: &&i32| {
            tree.0
                .get(id)
                .is_some_and(|node| node.user_id == Some(user_id))
        };
        let gone: Vec<i32> = tree
            .0
            .keys()
            .filter(|id| !kept.contains(id))
            .copied()
            .collect();
        let blanked: Vec<i32> = kept.iter().filter(is_own).copied().collect();
        let cleared = [gone.as_slice(), blanked.as_slice()].concat();
        for statement in [
            "DELETE FROM comment_likes WHERE comment_id = ANY($1)",
            "DELETE FROM comment_reports WHERE comment_id = ANY($1)",
        ] {
            let clear = sqlx::query(statement).bind(&cleared);
            clear.execute(&mut *self.0).await?;
        }
        // One statement for all of them: a reply and what it answers go together.
        let delete = sqlx::query("DELETE FROM comments WHERE id = ANY($1)").bind(&gone);
        delete.execute(&mut *self.0).await?;
        let blank = "UPDATE comments SET user_id = NULL, text = '' WHERE id = ANY($1)";
        sqlx::query(blank)
            .bind(&blanked)
            .execute(&mut *self.0)
            .await?;
        for above in tree.above() {
            self.prune_placeholders(Some(above)).await?;
        }
        if !blanked.is_empty() {
            let count = blanked.len();
            tracing::info!("{count} comments of account {user_id} stay as placeholders");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(nodes: &[(i32, Option<i32>, Option<i32>)]) -> Tree {
        let node = |&(id, parent_id, user_id)| {
            let node = Node {
                id,
                parent_id,
                user_id,
            };
            (id, node)
        };
        Tree(nodes.iter().map(node).collect())
    }

    #[test]
    fn what_others_wrote_stays_with_what_it_hangs_from() {
        // 1 is the account's, answered by 2 of its own, answered by somebody else's 3; 4 answers 3
        // and 5 answers 1, both its own. 6 is its own beneath a comment that isn't here.
        let tree = tree(&[
            (1, None, Some(7)),
            (2, Some(1), Some(7)),
            (3, Some(2), Some(8)),
            (4, Some(3), Some(7)),
            (5, Some(1), Some(7)),
            (6, Some(99), Some(7)),
        ]);
        assert_eq!(tree.kept(7), BTreeSet::from([1, 2, 3]));
        assert_eq!(tree.above(), BTreeSet::from([99]));
    }

    #[test]
    fn a_placeholder_alone_holds_nothing_up() {
        let tree = tree(&[(1, None, Some(7)), (2, Some(1), None)]);
        assert!(tree.kept(7).is_empty());
    }
}
