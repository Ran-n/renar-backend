/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:56:43.277797
+ Revised: 	2026/12/29 18:33:55.033223
*/

//! Looking only at what is new gives what the whole history gives.
//!
//! Two accounts live the same made-up lives, step by step: taps, dates typed later, watches taken
//! away, a catalogue that changes its mind, episodes that leak, years that end. One is always looked at for its news and
//! the other from its whole history. After each look both must have the same badges and streak.

mod leaks;
mod streak;

use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, TimeDelta, Utc};
use renar_platform_database::{Database, History};
use renar_platform_settings::DatabaseLimits;
use renar_test_database::{Session, TestSchema};

use super::{Look, look};
use crate::badges::award::{Reading, Telling, evaluate_at};
use crate::badges::catalog::{CATALOG, FINALE};
use crate::badges::complete::{About, Standing, standings};

const BY_NEWS: i32 = 1;
const BY_ALL: i32 = 2;
const LIMITS: DatabaseLimits = DatabaseLimits {
    statement_s: 30,
    idle_transaction_s: 30,
    connections: 15,
    connect_s: 30,
};
const LIVES: u64 = 16;
const STEPS: usize = 120;

/// Shows 1 and 2 are in both libraries, with the film 3 and the long show 5, which aired years ago and
/// has specials, and the short one 6, seen whole in one sitting; show 4 takes the entry of one of them at times. Each has seen the only episode of so many
/// small shows on air that one finale more is a level. The day it is in the story is in `story`, and the triggers go by it.
const WORLD: &str = "CREATE TABLE story (today date NOT NULL);
    INSERT INTO story VALUES ('{day}');
    DO $$ BEGIN EXECUTE replace(pg_get_functiondef('_note_episode_days'::regproc),
        'current_date', '(SELECT today FROM story)'); END $$;
    INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now()
    FROM generate_series(1, 2) AS n;
    INSERT INTO titles (id, media_type, title, poster_url, show_status, created_at, updated_at)
    SELECT n, CASE n WHEN 3 THEN 'film' ELSE 'tv_show' END::mediatype, 'T' || n, 'p.jpg',
        CASE n WHEN 3 THEN NULL ELSE 'Returning Series' END, now(), now()
    FROM generate_series(1, 4) AS n;
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    SELECT title, season, n, date '{day}' + (season - 1) * 14 + n * title - 2, now()
    FROM unnest(ARRAY[1, 2, 4]) AS title, generate_series(1, 2) AS season,
        generate_series(1, 12) AS n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at)
    SELECT u * 10 + t, u, t, 'watching', 0, false, now(), now()
    FROM generate_series(1, 2) AS u, generate_series(1, 3) AS t;
    INSERT INTO titles (id, media_type, title, poster_url, show_status, created_at, updated_at)
    SELECT n, 'tv_show'::mediatype, 'T' || n, 'p.jpg', 'Ended', now(), now()
    FROM generate_series(5, 6) AS n UNION ALL
    SELECT 100 + n, 'tv_show'::mediatype, 'T' || 100 + n, 'p.jpg', 'Ended', now(), now()
    FROM generate_series(1, {small}) AS n;
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    SELECT 5, n % 2, n, date '2010-01-01' + n, now() FROM generate_series(1, 5) AS n UNION ALL
    SELECT 5, 1, n, date '2010-01-01' + n, now() FROM generate_series(6, 70) AS n UNION ALL
    SELECT 5, 1, n, date '2010-01-01' + n, now() FROM generate_series(2, 4, 2) AS n UNION ALL
    SELECT 6, 1, n, date '2010-01-01' + n, now() FROM generate_series(1, 4) AS n UNION ALL
    SELECT 100 + n, 1, 1, date '{day}' - 1, now() FROM generate_series(1, {small}) AS n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at)
    SELECT u * 1000 + t.id, u, t.id, 'watching', 0, false, now(), now()
    FROM generate_series(1, 2) AS u, titles AS t WHERE t.id >= 5;
    INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin)
    SELECT id, 1, 1, '{day}', 'marked' FROM media_items WHERE title_id > 100;";

/// What was earned in a life, and the rare things that happened in it.
const EARNED: &str = "SELECT DISTINCT badge_code FROM user_badges
    UNION SELECT 'a binge of days' FROM user_badges WHERE badge_code = 'binge' AND tier >= 7
    UNION SELECT 'complete ' || badge_code FROM user_badges WHERE completed_at IS NOT NULL
    UNION SELECT 'told complete' FROM notifications WHERE body LIKE '%complete'";
const RARE: [&str; 4] = [
    "a binge of days",
    "complete on_air",
    "complete binge",
    "told complete",
];

/// What one of the two has and the other hasn't: badges, with when each was reached, whether it was
/// told and its picture; and the streak.
const DIFFERENT: &str = "WITH has AS (
        SELECT user_id, concat_ws('|', badge_code, coalesce(title_id::text, '-'), tier, earned_at,
            seen_at IS NULL, completed_at IS NOT NULL, (SELECT string_agg(p.title_id::text, ',' ORDER BY place)
                FROM user_badge_titles p WHERE badge_id = b.id)) AS what
        FROM user_badges b
        UNION ALL SELECT user_id, concat_ws('|', 'streak', last_day, run_days, longest)
        FROM user_streaks
        UNION ALL SELECT user_id, concat_ws('|', 'told', title, body, count(*))
        FROM notifications GROUP BY user_id, title, body)
    SELECT string_agg(user_id::text, ',') || ' has ' || what FROM has
    GROUP BY what HAVING count(*) <> 2 ORDER BY 1";

/// What only one of the two lived: a fault of the story and not of the badges.
const LIVED_APART: &str = "WITH lived AS (
        SELECT user_id, concat_ws('|', title_id, coalesce(season::text, '-'),
            coalesce(episode::text, '-'), watched_at, coalesce(utc_offset_minutes::text, '-'),
            date_origin, coalesce(w.rating::text, '-')) AS what
        FROM watch_events w JOIN media_items m ON m.id = media_item_id
        UNION ALL SELECT user_id, concat_ws('|', 'mark', title_id, season, episode, watched_at,
            coalesce(date_origin::text, '-'), from_export)
        FROM episode_watches JOIN media_items m ON m.id = media_item_id
        UNION ALL SELECT user_id, 'entry ' || title_id FROM media_items)
    SELECT string_agg(user_id::text, ',') || ' lived ' || what FROM lived GROUP BY what
    HAVING count(*) FILTER (WHERE user_id = 1) <> count(*) FILTER (WHERE user_id = 2) ORDER BY 1";

/// Numbers that look random and are the same in every run (`SplitMix64`).
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (mixed ^ (mixed >> 31)) % end
    }

    fn between(&mut self, first: i64, last: i64) -> i64 {
        let many = u64::try_from(last - first + 1).expect("some");
        first + i64::try_from(self.below(many)).expect("few")
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        let place = self.below(of.len() as u64);
        of[usize::try_from(place).expect("few")]
    }
}

/// How often the news were enough, and how often they were not.
#[derive(Debug, Default)]
struct Looks {
    enough: usize,
    too_little: usize,
}

struct Life {
    chance: Chance,
    now: DateTime<Utc>,
    looked_at: DateTime<Utc>,
    /// How long the longest pauses are, in hours.
    pause: i64,
    schema: TestSchema,
    /// Where the story is written and read.
    session: Session,
    database: Database,
    looks: Looks,
}

impl Life {
    async fn new(seed: u64) -> Self {
        let schema = TestSchema::new().await;
        let database = Database::new(&schema.address(), LIMITS).expect("an address");
        let made = database.prepare(History::OURS).await;
        made.expect("an empty schema");
        // Half of them are a few weeks around a new year; the others go on for years.
        let (start, pause) = if seed.is_multiple_of(2) {
            ("2021-12-10T18:00:00Z", 26)
        } else {
            ("2020-12-10T18:00:00Z", 24 * 40)
        };
        let now: DateTime<Utc> = start.parse().expect("a moment");
        let small = FINALE.thresholds[0] - 1;
        let world = WORLD
            .replace("{day}", &now.date_naive().to_string())
            .replace("{small}", &small.to_string());
        schema.run(&world).await;
        let session = schema.stay("").await;
        Self {
            chance: Chance(seed),
            now,
            looked_at: now,
            pause,
            schema,
            session,
            database,
            looks: Looks::default(),
        }
    }

    /// A tap or something like one, of whatever airs about now or of anything.
    fn watch(&mut self, (origin, at): (&str, DateTime<Utc>)) -> String {
        let clock = self.chance.one(&["NULL", "0", "60", "-300", "600"]);
        let which = if self.chance.below(3) == 0 {
            "title_id < 9 ORDER BY abs(episode_number - {n}), title_id, season"
        } else {
            "true ORDER BY abs(air_date - date '{day}'), episode_number, title_id"
        };
        let which = which
            .replace("{n}", &self.chance.between(1, 12).to_string())
            .replace("{day}", &self.now.date_naive().to_string());
        let entry = "SELECT id FROM media_items WHERE user_id = {u} AND title_id";
        let place = if self.chance.below(6) == 0 {
            format!("SELECT ({entry} = 3) AS id, NULL::int AS season, NULL::int AS episode")
        } else {
            format!(
                "SELECT id, season, episode_number AS episode FROM (SELECT media_items.id, season,
                    episode_number, air_date, title_id FROM media_items JOIN episodes USING (title_id)
                    WHERE user_id = {{u}}) AS known WHERE {which} LIMIT 1"
            )
        };
        format!(
            "INSERT INTO watch_events (media_item_id, season, episode, watched_at, utc_offset_minutes,
                date_origin)
            SELECT id, season, episode, '{at}', {clock}, '{origin}' FROM ({place}) AS place
            WHERE id IS NOT NULL;"
        )
    }

    /// Several of a show, a while apart.
    fn sitting(&mut self) -> String {
        let (show, first, many) = match self.chance.below(4) {
            0 => (5, self.chance.between(1, 30), self.chance.between(12, 45)),
            1 => (6, 1, 3),
            _ => {
                let show = self.chance.between(1, 2);
                (show, self.chance.between(1, 6), self.chance.between(3, 12))
            }
        };
        let minutes = self.chance.between(5, 200);
        let now = self.now;
        self.now += TimeDelta::minutes(minutes * many);
        format!(
            "INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin)
            SELECT m.id, 1, {first} + n, timestamptz '{now}' + n * interval '{minutes} minutes',
                'marked'
            FROM media_items m, generate_series(0, {many}) AS n
            WHERE user_id = {{u}} AND title_id = {show};"
        )
    }

    /// An import of another service, or of a file of ours, of what aired until now: some on the day.
    fn import(&mut self) -> String {
        let show = self.chance.one(&["1", "2", "4"]);
        let origin = self
            .chance
            .one(&["'imported'", "'imported'", "NULL", "'assumed'"]);
        let (first, many) = (self.chance.between(1, 9), self.chance.between(1, 8));
        let file = self.chance.one(&["NULL", "NULL", "true"]);
        let late = self.chance.between(0, 60);
        let today = self.now.date_naive();
        format!(
            "INSERT INTO episode_watches (media_item_id, season, episode, watched_at, date_origin,
                from_export)
            SELECT m.id, season, episode_number, air_date + interval '{late} hours', {origin}, {file}
            FROM media_items m JOIN episodes USING (title_id)
            WHERE user_id = {{u}} AND title_id = {show} AND air_date < date '{today}' - 3
                AND episode_number BETWEEN {first} AND {first} + {many} ON CONFLICT DO NOTHING;"
        )
    }

    /// A change of something that was imported.
    fn regret_import(&mut self) -> String {
        let (season, episode) = (self.chance.between(1, 2), self.chance.between(1, 12));
        let these = format!(
            "season = {season} AND episode = {episode}
                AND media_item_id IN (SELECT id FROM media_items WHERE user_id = {{u}})"
        );
        if self.chance.below(2) == 0 {
            return format!("DELETE FROM episode_watches WHERE {these};");
        }
        format!("UPDATE episode_watches SET date_origin = 'edited' WHERE {these};")
    }

    /// A change of one watch of the past.
    fn regret(&mut self) -> String {
        let back = self.chance.between(0, 8);
        let one = format!(
            "(SELECT w.id FROM watch_events w JOIN media_items m ON m.id = media_item_id
                WHERE user_id = {{u}} ORDER BY w.id DESC OFFSET {back} LIMIT 1)"
        );
        let hours = self.chance.between(1, 90);
        match self.chance.below(4) {
            0 => format!("DELETE FROM watch_events WHERE id = {one};"),
            1 => format!("UPDATE watch_events SET date_origin = 'edited' WHERE id = {one};"),
            2 => format!("UPDATE watch_events SET rating = 5 WHERE id = {one};"),
            _ => format!(
                "UPDATE watch_events SET watched_at = watched_at - interval '{hours} hours'
                WHERE id = {one};"
            ),
        }
    }

    /// An entry that goes, or that is now of another title.
    fn entry(&mut self) -> String {
        let title = self.chance.between(1, 2);
        let entry =
            format!("(SELECT id FROM media_items WHERE user_id = {{u}} AND title_id = {title})");
        if self.chance.below(2) == 0 {
            return format!(
                "DELETE FROM watch_events WHERE media_item_id = {entry};
                DELETE FROM episode_watches WHERE media_item_id = {entry};
                DELETE FROM media_items WHERE id = {entry};
                INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
                    created_at, updated_at)
                SELECT {{u}} * 10 + {title}, {{u}}, {title}, 'watching', 0, false, now(), now()
                ON CONFLICT DO NOTHING;"
            );
        }
        let (from, to) = if self.chance.below(2) == 0 {
            (title, 4)
        } else {
            (4, title)
        };
        format!(
            "UPDATE media_items SET title_id = {to} WHERE user_id = {{u}} AND title_id = {from}
                AND NOT EXISTS (SELECT FROM media_items WHERE user_id = {{u}} AND title_id = {to});"
        )
    }

    /// Something the catalogue says otherwise now.
    fn catalogue(&mut self) -> String {
        let title = self.chance.one(&["1", "2", "4"]);
        let number = self.chance.between(1, 12);
        let day = self.now.date_naive() + TimeDelta::days(self.chance.between(-4, 9));
        let one = format!("title_id = {title} AND season = 2 AND episode_number");
        match self.chance.below(4) {
            0 => {
                let status = self.chance.one(&["Ended", "Canceled", "Returning Series"]);
                format!("UPDATE titles SET show_status = '{status}' WHERE id = {title};")
            }
            1 => format!("UPDATE episodes SET air_date = '{day}' WHERE {one} = {number};"),
            2 => format!("DELETE FROM episodes WHERE {one} >= {number};"),
            _ => format!(
                "INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
                SELECT {title}, 2, n, date '{day}' + n - {number}, now()
                FROM generate_series(1, {number}) AS n ON CONFLICT DO NOTHING;"
            ),
        }
    }

    /// What happens next, to be run for each of the two unless it is of the catalogue.
    fn step(&mut self) -> String {
        let far = self.chance.between(1, 24 * 40);
        let near = self.chance.between(1, 72);
        let now = self.now;
        match self.chance.below(30) {
            0..12 => self.watch(("marked", now)),
            12..15 => self.sitting(),
            15 => self.watch(("marked", now - TimeDelta::hours(far))),
            16 => self.watch(("marked", now + TimeDelta::hours(near))),
            17 => self.watch(("imported", now - TimeDelta::hours(far))),
            18 | 19 => self.regret(),
            20 => self.entry(),
            24 | 25 => self.import(),
            26 => self.regret_import(),
            27.. => self.leak(),
            21 => format!(
                "INSERT INTO user_badges (user_id, badge_code, tier, earned_at)
                VALUES ({{u}}, 'year', extract(year FROM timestamptz '{now}'), '{now}')
                ON CONFLICT DO NOTHING;"
            ),
            _ => self.catalogue(),
        }
    }

    /// Runs what happens, and gives the last look and the changes of the catalogue the time of the story.
    async fn live(&mut self) {
        let step = self.step();
        let both = [BY_NEWS, BY_ALL].map(|user| step.replace("{u}", &user.to_string()));
        let (first, second) = (&both[0], if step.contains("{u}") { &both[1] } else { "" });
        let now = self.now;
        let run = format!(
            "UPDATE story SET today = '{}';
            UPDATE badge_evaluations SET evaluated_at = '{}'; {first} {second}
            UPDATE title_fact_changes SET changed_at = '{now}' WHERE changed_at > now() - interval '1 day';
            UPDATE badge_dues SET since = '{now}' WHERE since > now() - interval '1 day';",
            now.date_naive(),
            self.looked_at
        );
        self.session.run(&run).await;
    }

    fn rest(&mut self) {
        self.now += match self.chance.below(20) {
            0..8 => TimeDelta::minutes(self.chance.between(1, 90)),
            8..17 => TimeDelta::hours(self.chance.between(18, 26)),
            _ => TimeDelta::hours(self.chance.between(1, self.pause)),
        };
    }

    /// Whether the news would do now, without changing anything. It ends its transaction itself: a
    /// dropped one is undone a moment later, and until then the next look finds what is due held and
    /// passes over it.
    async fn count(&mut self) {
        let mut work = self.database.begin().await.expect("a transaction");
        let due = work.badge_due(BY_NEWS).await.expect("a look");
        let last = work.last_evaluation(BY_NEWS).await.expect("a look");
        if let Some(last) = last {
            let due = due.map(|waiting| waiting.due);
            let seen = look(&mut work, (BY_NEWS, due, last), self.now).await;
            match seen.expect("a look") {
                Look::Nothing => {}
                Look::Enough(..) => self.looks.enough += 1,
                Look::TooLittle => self.looks.too_little += 1,
            }
        }
        work.commit().await.expect("the end of the look");
    }

    /// How the badges about shows look on somebody's shelf.
    async fn standings(&self, user: i32) -> HashMap<About, Standing> {
        let codes = CATALOG.map(|badge| badge.code);
        let mut work = self.database.begin().await.expect("a transaction");
        let stored = work.shelf(user, &codes).await.expect("the shelf");
        let standings = standings(&mut work, (user, &stored), self.now).await;
        work.commit().await.expect("the end of the look");
        standings.expect("a look")
    }

    async fn compare(&mut self, step: usize) {
        let apart = self.session.lines(LIVED_APART).await;
        assert!(apart.is_empty(), "step {step}, the story: {apart:?}");
        self.count().await;
        for (user, reading) in [(BY_NEWS, Reading::News), (BY_ALL, Reading::Whole)] {
            let asked = (user, Telling::News, reading);
            let given = evaluate_at(&self.database, asked, self.now).await;
            given.expect("worked out");
        }
        self.looked_at = self.now;
        let [one, other] = [self.standings(BY_NEWS).await, self.standings(BY_ALL).await];
        assert_eq!(one, other, "step {step}, {}", self.now);
        let different = self.session.lines(DIFFERENT).await;
        assert!(
            different.is_empty(),
            "step {step}, {}: {different:?}",
            self.now
        );
    }
}

/// How one life went: its looks, and the badges it earned.
async fn lived(seed: u64) -> (Looks, Vec<String>) {
    let mut life = Life::new(seed).await;
    for step in 0..STEPS {
        life.live().await;
        // Now and then two things happen before anybody looks.
        if life.chance.below(4) > 0 {
            life.compare(step).await;
        }
        life.rest();
    }
    life.compare(STEPS).await;
    let earned = life.session.lines(EARNED).await;
    life.database.close().await;
    life.schema.remove().await;
    (life.looks, earned)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_news_earn_what_the_whole_history_earns() {
    let lives: Vec<_> = (0..LIVES).map(|seed| tokio::spawn(lived(seed))).collect();
    let (mut enough, mut too_little) = (0, 0);
    let mut earned = BTreeSet::new();
    for (seed, life) in lives.into_iter().enumerate() {
        let (looks, badges) = life.await.unwrap_or_else(|e| panic!("life {seed}: {e}"));
        enough += looks.enough;
        too_little += looks.too_little;
        earned.extend(badges);
    }
    // Each way was tried, and each badge given.
    assert!(
        enough > 100 && too_little > 100,
        "{enough} and {too_little}"
    );
    let all = CATALOG.iter().map(|badge| badge.code).chain(RARE);
    let missing: Vec<_> = all.filter(|one| !earned.contains(*one)).collect();
    assert!(missing.is_empty(), "nobody had {missing:?}");
}
