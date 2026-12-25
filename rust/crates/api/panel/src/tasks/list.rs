/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:07:20.179954
+ Revised: 	2026/12/25 19:07:20.179954
*/

//! The chores there are, with the words the page has for them.

/// One chore of the server.
pub struct Task {
    pub key: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    /// The part of the page it is in.
    pub group: &'static str,
    /// How often it is done when nobody said.
    pub minutes: i32,
}

/// All of them, in the order of the page.
pub const TASKS: [Task; 12] = [
    Task {
        key: "episode_check",
        label: "Episode check",
        about: "Poll TMDB for new episodes on tracked shows and create notifications.",
        group: "TV Shows",
        minutes: 360,
    },
    Task {
        key: "episode_history_sync",
        label: "Episode history sync",
        about: "Backfill the episodes table for tracked, non-dropped shows.",
        group: "TV Shows",
        minutes: 360,
    },
    Task {
        key: "film_check",
        label: "Film release check",
        about: "Poll TMDB for upcoming release dates on tracked want-to-watch films.",
        group: "Films",
        minutes: 360,
    },
    Task {
        key: "strike_cleanup",
        label: "Strike cleanup",
        about: "Drop abuse-strike rows nobody has touched in 30 days.",
        group: "Security",
        minutes: 60,
    },
    Task {
        key: "email_confirmation_cleanup",
        label: "Email confirmation cleanup",
        about: "Delete accounts that never confirmed their email within the days set on Site Settings.",
        group: "Security",
        minutes: 360,
    },
    Task {
        key: "export_cleanup",
        label: "Export cleanup",
        about: "Delete ready personal-data exports past their account's expiry window (free: 7 days, premium: 1 day) so the files don't sit on disk indefinitely.",
        group: "Security",
        minutes: 360,
    },
    Task {
        key: "tmdb_metadata_resync",
        label: "TMDB metadata resync",
        about: "Refresh poster/backdrop/details for every tracked title, so a poster TMDB later changes upstream eventually reaches us — unlike episode_check and film_check, this covers completed/dropped/ended titles too.",
        group: "General",
        minutes: 2880,
    },
    Task {
        key: "account_purge",
        label: "Account purge",
        about: "Permanently delete accounts past their self-requested deletion grace period, forget released usernames past their cooldown, and delete moderation decisions 6 months after their measure ended.",
        group: "Security",
        minutes: 360,
    },
    Task {
        key: "title_gc",
        label: "Title cleanup",
        about: "Delete stub titles that an answer showed (search, trending, details) and that no library entry, comment, review, list, rating or link keeps, once they were not seen for 30 days; then forget people no title references.",
        group: "General",
        minutes: 1440,
    },
    Task {
        key: "unmatched_title_retry",
        label: "Unmatched title retry",
        about: "Re-attempt a TMDB match for every title that came out of an import unmatched (no poster, no episode tracking), so a stuck entry heals on its own instead of needing the user to re-import or relink it by hand.",
        group: "General",
        minutes: 360,
    },
    Task {
        key: "adaptations_refresh",
        label: "Adaptations refresh",
        about: "Ask Wikidata again which films and series are based on which books, for the titles whose links are 30 days old (oldest first, 200 a run).",
        group: "Books",
        minutes: 1440,
    },
    Task {
        key: "book_edition_guess",
        label: "Book edition guess",
        about: "Guess the edition of books added while Open Library was down, in their reader's language (oldest first, 200 a run; stops while Open Library is down).",
        group: "Books",
        minutes: 1440,
    },
];
