/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:30:31.807279
+ Revised: 	2026/12/29 17:07:27.790871
*/

//! Which periodic tasks there are, and what an operator chose for them. How a run went is written
//! down by [`Database::record_run`].

use crate::{Database, Result};

/// A periodic task, as the panel shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskSpec {
    /// Its name in the database and for the commands.
    pub key: &'static str,
    /// Its name in the panel.
    pub label: &'static str,
    /// What it does.
    pub about: &'static str,
    /// The heading it is under.
    pub group: &'static str,
    /// Minutes between two runs, unless an operator chose others.
    pub interval_minutes: i32,
}

/// The minutes an operator may choose: up to a week.
pub const INTERVALS: std::ops::RangeInclusive<i32> = 1..=10080;

const fn task(
    (key, label): (&'static str, &'static str),
    (group, interval_minutes): (&'static str, i32),
    about: &'static str,
) -> TaskSpec {
    TaskSpec {
        key,
        label,
        about,
        group,
        interval_minutes,
    }
}

/// Every one, in the order the panel lists them.
pub const TASKS: [TaskSpec; 13] = [
    task(
        ("episode_check", "Episode check"),
        ("TV Shows", 360),
        "Poll TMDB for new episodes on tracked shows and create notifications.",
    ),
    task(
        ("episode_history_sync", "Episode history sync"),
        ("TV Shows", 360),
        "Backfill the episodes table for tracked, non-dropped shows.",
    ),
    task(
        ("leak_check", "Leak check"),
        ("TV Shows", 60),
        "Look for signs that an episode got out before its air date, for the shows followed by \
         accounts that turned that on: open it when two sources agree, else leave it on the Leaks \
         page. Does nothing without a proxy (LEAKS_PROXY_URL).",
    ),
    task(
        ("film_check", "Film release check"),
        ("Films", 360),
        "Poll TMDB for upcoming release dates on tracked want-to-watch films.",
    ),
    task(
        ("strike_cleanup", "Strike cleanup"),
        ("Security", 60),
        "Drop abuse-strike rows nobody has touched in 30 days.",
    ),
    task(
        ("email_confirmation_cleanup", "Email confirmation cleanup"),
        ("Security", 360),
        "Delete accounts that never confirmed their email within the days set on Site Settings, and \
         forget mailed codes a day after they expired.",
    ),
    task(
        ("export_cleanup", "Export cleanup"),
        ("Security", 360),
        "Delete ready personal-data exports past their account's expiry window (free: 7 days, \
         premium: 1 day) so the files don't sit on disk indefinitely, and files that no export has.",
    ),
    task(
        ("tmdb_metadata_resync", "TMDB metadata resync"),
        ("General", 2880),
        "Refresh poster/backdrop/details for every tracked title, so a poster TMDB later changes \
         upstream eventually reaches us \u{2014} unlike episode_check and film_check, this covers \
         completed/dropped/ended titles too.",
    ),
    task(
        ("account_purge", "Account purge"),
        ("Security", 360),
        "Permanently delete accounts past their self-requested deletion grace period, forget \
         released usernames past their cooldown, delete moderation decisions 6 months after their \
         measure ended, and forget sign-ins and daily request counts after 400 days.",
    ),
    task(
        ("title_gc", "Title cleanup"),
        ("General", 1440),
        "Delete stub titles that an answer showed (search, trending, details) and that no library \
         entry, comment, review, list, rating or link keeps, once they were not seen for 30 days; \
         then forget people no title references, and delete pictures that nothing shows.",
    ),
    task(
        ("unmatched_title_retry", "Unmatched title retry"),
        ("General", 360),
        "Re-attempt a TMDB match for every title that came out of an import unmatched (no poster, \
         no episode tracking), so a stuck entry heals on its own instead of needing the user to \
         re-import or relink it by hand.",
    ),
    task(
        ("adaptations_refresh", "Adaptations refresh"),
        ("Books", 1440),
        "Ask Wikidata again which films and series are based on which books, for the titles whose \
         links are 30 days old (oldest first, 200 a run).",
    ),
    task(
        ("book_edition_guess", "Book edition guess"),
        ("Books", 1440),
        "Guess the edition of books added while Open Library was down, in their reader's language \
         (oldest first, 200 a run; stops while Open Library is down).",
    ),
];

impl TaskSpec {
    /// The task of this name.
    #[must_use]
    pub fn named(key: &str) -> Option<&'static Self> {
        TASKS.iter().find(|task| task.key == key)
    }
}

impl Database {
    /// Turns a task on.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn enable_task(&self, task: &TaskSpec) -> Result<()> {
        let set = "INSERT INTO periodic_task_runs (task_key, enabled) VALUES ($1, true)
            ON CONFLICT (task_key) DO UPDATE SET enabled = true";
        sqlx::query(set).bind(task.key).execute(&self.pool).await?;
        Ok(())
    }

    /// Turns a task off. A run under way goes on to its end.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn disable_task(&self, task: &TaskSpec) -> Result<()> {
        let set = "INSERT INTO periodic_task_runs (task_key, enabled) VALUES ($1, false)
            ON CONFLICT (task_key) DO UPDATE SET enabled = false";
        sqlx::query(set).bind(task.key).execute(&self.pool).await?;
        Ok(())
    }

    /// Sets the minutes between two runs, which the caller has checked against [`INTERVALS`].
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_task_interval(&self, task: &TaskSpec, minutes: i32) -> Result<()> {
        let set = "INSERT INTO periodic_task_runs (task_key, interval_minutes) VALUES ($1, $2)
            ON CONFLICT (task_key) DO UPDATE SET interval_minutes = $2";
        let set = sqlx::query(set).bind(task.key).bind(minutes);
        set.execute(&self.pool).await?;
        Ok(())
    }
}
