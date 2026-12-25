/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:05:53.797504
+ Revised: 	2026/12/25 17:08:54.312625
*/

//! Writing and deleting a comment.

use axum::http::StatusCode;
use renar_api_shared::{Answer, ApiError, Call, Choice, Fields, Text, Whole, empty, json};
use renar_api_titles::NamedTitle;
use renar_model_titles::Kind;
use renar_platform_database::Work;
use renar_platform_database::social::{NewComment, ThreadKey, ThreadRoot};

use super::{CHANGED, DEEPEST, reading};
use crate::asking::{NOT_FOUND, only_number, or_gone};

const LONGEST_TEXT: usize = 2000;
const LONGEST_NAME: usize = 300;
const NO_PARENT: ApiError = ApiError::Refused(StatusCode::NOT_FOUND, "Parent comment not found");
const OTHER_THREAD: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "Parent comment is not in this thread",
);
const TOO_DEEP: ApiError = ApiError::Refused(
    StatusCode::UNPROCESSABLE_ENTITY,
    "Reply nesting limit reached",
);

/// What someone wants to say, and where.
struct Posted {
    title: NamedTitle,
    season: Option<i32>,
    episode: Option<i32>,
    parent_id: Option<i64>,
    text: String,
}

fn number(body: &mut Fields, name: &'static str, (least, most): (i64, i64)) -> Option<i32> {
    let number = body.optional(name, &Whole::between(least, most))?;
    i32::try_from(number).ok()
}

impl Posted {
    fn read(body: &mut Fields) -> Self {
        let kind = body.required("media_type", &Choice::<Kind>::of(&Kind::STORED));
        let name = Text::trimmed().nullable().long(1, LONGEST_NAME);
        let title = NamedTitle {
            id: number(body, "title_id", (1, i32::MAX.into())),
            kind: Some(kind),
            name: body.optional("title", &name),
        };
        let posted = Self {
            title,
            season: number(body, "season", (0, 1000)),
            episode: number(body, "episode", (0, 10_000)),
            parent_id: body.optional("parent_id", &Whole::from(1)),
            text: body.required("text", &Text::trimmed().long(1, LONGEST_TEXT)),
        };
        if body.is_sound() {
            posted.check_scope(body, kind);
        }
        posted
    }

    /// A thread is a whole title, or one episode of a series named by its season and number.
    fn check_scope(&self, body: &mut Fields, kind: Kind) {
        let names_an_episode = self.season.is_some() || self.episode.is_some();
        if kind != Kind::Series && names_an_episode {
            body.refuse("a film or book thread has no season or episode");
        } else if self.season.is_some() != self.episode.is_some() {
            body.refuse("season and episode must be given together");
        }
    }
}

/// Refuses a reply whose parent is missing, hidden, in another thread or too deep. A placeholder
/// says nothing to reply to.
async fn check_parent(
    work: &mut Work,
    (reader, parent): (i32, i64),
    thread: ThreadKey,
) -> Result<(), ApiError> {
    let found = work.reply_parent(parent).await?.ok_or(NO_PARENT)?;
    let author = found.user_id.ok_or(NO_PARENT)?;
    if work.is_hidden(reader, author).await? {
        return Err(NO_PARENT);
    }
    let episode = (found.season, found.episode);
    let wanted = thread.episode.unzip();
    if found.title_id != thread.title_id || episode != wanted {
        return Err(OTHER_THREAD);
    }
    if usize::try_from(found.depth).map_or(true, |depth| depth + 1 >= DEEPEST) {
        return Err(TOO_DEEP);
    }
    Ok(())
}

/// Stores the comment in a thread, and says which.
async fn store(
    work: &mut Work,
    writer: i32,
    posted: &Posted,
) -> Result<(i32, ThreadKey), ApiError> {
    // A title named by its number must be there; one named by its name is made if new.
    let title = posted.title.hold(work).await?;
    let key = ThreadKey {
        title_id: title.id,
        episode: posted.season.zip(posted.episode),
    };
    let place = match posted.parent_id {
        Some(parent) => {
            check_parent(work, (writer, parent), key).await?;
            ThreadRoot::Answers(parent)
        }
        None => ThreadRoot::Starts {
            title_id: key.title_id,
            episode: key.episode,
        },
    };
    let new = NewComment {
        user_id: writer,
        place,
        text: &posted.text,
    };
    let id = work.add_comment(&new).await;
    Ok((id.map_err(or_gone(NO_PARENT))?, key))
}

/// `POST /comments`
pub async fn create(mut call: Call) -> Answer {
    let sent = call.json().await?;
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let mut body = sent.fields();
    let posted = Posted::read(&mut body);
    body.finish()?;
    let (id, key) = store(&mut work, account.id, &posted).await?;
    work.commit().await?;
    call.app.events.publish(account.id, CHANGED);
    let told = reading::written(&call.app, (account.id, key), id).await?;
    json(StatusCode::CREATED, &told.ok_or(NOT_FOUND)?)
}

/// `DELETE /comments/{comment_id}`: the replies beneath go with it.
pub async fn remove(call: Call) -> Answer {
    let (mut work, account) = call.app.signed_in(&call.asked).await?;
    let id = only_number(&call, "comment_id")?;
    let found = work.comment_author(id).await?;
    let (_, parent) = found
        .filter(|(author, _)| *author == Some(account.id))
        .ok_or(NOT_FOUND)?;
    work.delete_comment(id).await?;
    // The last reply under a deleted account's comment takes it along.
    work.prune_placeholders(parent).await?;
    work.commit().await?;
    call.app.events.publish(account.id, CHANGED);
    Ok(empty())
}
