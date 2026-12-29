/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:23:06.363712
+ Revised: 	2026/12/29 23:41:40.134628
*/

//! Which episodes are out for somebody: those whose day has come and, for an account that shows
//! leaks, those that got out before it. Every statement that asks whether an episode aired takes its
//! condition from here.
//!
//! An account can turn leaks off, and a leak can turn out to be false. What was watched before then
//! stays, so it may be of an episode that isn't out for its owner any more. Such an early mark counts in
//! what they watched, and can't stand for one of the episodes that are out.
//!
//! What others see doesn't depend on a leak at all: nothing that somebody did with an episode is theirs to know
//! before it airs.

/// Whom an answer about an entry is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eyes {
    /// Its owner, who sees leaks if their account shows them.
    Owner,
    /// Anyone else. They hear of an early watch once the episode has aired.
    Others,
}

impl Eyes {
    /// The account whose choice says what is out.
    pub(super) fn chooser(self, owner: i32) -> Option<i32> {
        (self == Self::Owner).then_some(owner)
    }
}

/// Whether the leak in `leak` is open.
macro_rules! is_open {
    () => {
        "leak.opened_at IS NOT NULL AND leak.refused_at IS NULL"
    };
}

/// Whether an account shows leaks. Not so for nobody (null).
macro_rules! shows_leaks {
    ($account:literal) => {
        concat!(
            "coalesce((SELECT shows_leaks FROM users WHERE id = ",
            $account,
            "), false)"
        )
    };
}

/// Whether an episode of the table or alias given leaked before it was to air, and is known to have
/// done so by a moment.
macro_rules! has_leaked {
    ($episode:literal, $moment:literal) => {
        concat!(
            "EXISTS (SELECT FROM episode_leaks AS leak WHERE leak.title_id = ",
            $episode,
            ".title_id AND leak.season = ",
            $episode,
            ".season AND leak.episode_number = ",
            $episode,
            ".episode_number AND leak.opened_at <= ",
            $moment,
            " AND leak.refused_at IS NULL)"
        )
    };
}

/// Whether an episode of the table or alias given is out on a day for an account, or for nobody in
/// particular (null). A leak counts from the moment it was opened, up to the one given. The account and
/// the leaks are only looked at for an episode that is still to air.
macro_rules! is_out {
    ($episode:literal, $day:literal, $account:literal) => {
        $crate::library::is_out!($episode, $day, $account, "now()")
    };
    ($episode:literal, $day:literal, $account:literal, $moment:literal) => {
        concat!(
            "(coalesce(",
            $episode,
            ".air_date <= ",
            $day,
            ", false) OR (",
            $crate::library::shows_leaks!($account),
            " AND ",
            $crate::library::has_leaked!($episode, $moment),
            "))"
        )
    };
}

/// The marks of the entry `media_items` on episodes that leaked and aren't out for an account on a day,
/// as `mark`. The leak may have been closed since. It begins with the leaks, so it costs next to nothing
/// for a series without any.
macro_rules! early_marks {
    ($day:literal, $account:literal) => {
        concat!(
            "FROM episode_leaks AS known JOIN episode_watches AS mark
                ON mark.media_item_id = media_items.id AND mark.season = known.season
                    AND mark.episode = known.episode_number
            JOIN episodes AS ahead ON ahead.title_id = known.title_id
                AND ahead.season = known.season AND ahead.episode_number = known.episode_number
            WHERE known.title_id = media_items.title_id AND known.opened_at IS NOT NULL AND NOT ",
            $crate::library::is_out!("ahead", $day, $account)
        )
    };
}

/// How many of those are of regular episodes.
macro_rules! early {
    ($day:literal, $account:literal) => {
        concat!(
            "(SELECT count(*)::int ",
            $crate::library::early_marks!($day, $account),
            " AND mark.season > 0)"
        )
    };
}

/// The day by which everybody who isn't its owner sees an entry.
macro_rules! official_day {
    () => {
        "(now() AT TIME ZONE 'UTC')::date"
    };
}

/// The episodes of a title that haven't aired by the official dates, as season, number and day: those whose day
/// is still to come, and those without a day, or not listed any more, that got out before it. Of any
/// other without a day nobody can say that it hasn't.
macro_rules! unaired {
    ($title:literal) => {
        concat!(
            "(SELECT season, episode_number, air_date FROM episodes WHERE title_id = ",
            $title,
            " AND air_date > ",
            $crate::library::official_day!(),
            " UNION ALL SELECT season, episode_number, NULL FROM episode_leaks AS known WHERE title_id = ",
            $title,
            " AND NOT EXISTS (SELECT FROM episodes AS listed WHERE listed.title_id = known.title_id
                AND listed.season = known.season AND listed.episode_number = known.episode_number
                AND listed.air_date IS NOT NULL))"
        )
    };
}

/// Whether an episode, by its title, season and number, is one of those.
macro_rules! is_unaired {
    ($title:literal, $season:literal, $number:literal) => {
        concat!(
            "EXISTS (SELECT FROM ",
            $crate::library::unaired!($title),
            " AS ahead WHERE ahead.season = ",
            $season,
            " AND ahead.episode_number = ",
            $number,
            ")"
        )
    };
}

/// The marks of the entry `media_items` on such episodes, as `mark`: what its owner alone knows of, whether they
/// leaked or not.
macro_rules! hidden_marks {
    () => {
        concat!(
            "FROM ",
            $crate::library::unaired!("media_items.title_id"),
            " AS ahead JOIN episode_watches AS mark ON mark.media_item_id = media_items.id
                AND mark.season = ahead.season AND mark.episode = ahead.episode_number"
        )
    };
}

/// Whether the entry `media_items` has any.
macro_rules! has_hidden {
    () => {
        concat!("EXISTS (SELECT ", $crate::library::hidden_marks!(), ")")
    };
}

/// Whether its owner watched nothing else.
macro_rules! has_only_hidden {
    () => {
        concat!(
            "(",
            $crate::library::has_hidden!(),
            " AND episodes_watched <= (SELECT count(*) ",
            $crate::library::hidden_marks!(),
            "))"
        )
    };
}

/// Whether what was kept of the entry `media_items` in `kept` counts still: one of the hidden marks was there
/// then. Whatever its episode's day is by now, and later marks don't bring it back.
macro_rules! is_kept {
    () => {
        concat!(
            "EXISTS (SELECT ",
            $crate::library::hidden_marks!(),
            " WHERE mark.id <= kept.last_mark)"
        )
    };
}

/// When others see the entry `media_items` as last changed. Before a change that they aren't to know of, if
/// that is the last one.
macro_rules! changed_for_others {
    () => {
        concat!(
            "coalesce((SELECT kept.changed_at FROM early_statuses AS kept
                WHERE kept.media_item_id = media_items.id AND kept.updated_at = media_items.updated_at AND ",
            $crate::library::is_kept!(),
            "), media_items.updated_at)"
        )
    };
}

/// Whether anything was kept of the entry `media_items`.
macro_rules! has_kept {
    () => {
        "EXISTS (SELECT FROM early_statuses WHERE media_item_id = media_items.id)"
    };
}

/// The newest entries of an account as others see them, so many at least, as `id` and `changed_at`. One of which
/// something was kept may be where it was before that, which is never higher up: so no entry that was changed
/// before all of so many others can belong to them, and none of those is looked at.
macro_rules! newest_for_others {
    ($account:literal, $many:literal) => {
        concat!(
            "(WITH plain AS MATERIALIZED (SELECT id, updated_at FROM media_items WHERE user_id = ",
            $account,
            " AND NOT ",
            $crate::library::has_kept!(),
            " ORDER BY updated_at DESC, id DESC LIMIT ",
            $many,
            ") SELECT id, updated_at AS changed_at FROM plain
            UNION ALL SELECT id, ",
            $crate::library::changed_for_others!(),
            " FROM media_items WHERE user_id = ",
            $account,
            " AND updated_at >= coalesce((SELECT min(updated_at) FROM plain HAVING count(*) >= ",
            $many,
            "), '-infinity') AND ",
            $crate::library::has_kept!(),
            ")"
        )
    };
}
pub(crate) use {
    changed_for_others, early_marks, has_hidden, has_kept, has_leaked, has_only_hidden,
    hidden_marks, is_kept, is_out, is_unaired, newest_for_others, official_day, shows_leaks,
    unaired,
};
pub(super) use {early, is_open};
