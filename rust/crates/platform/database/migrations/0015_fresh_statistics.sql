/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:37.929935
+ Revised: 	2026/12/28 04:21:24.914641
*/

-- PostgreSQL knows nothing yet of the tables that these changes wrote anew or filled, and would plan badly until it looks
-- at them by itself. An empty database has nothing to look at.
DO $$
BEGIN
    IF EXISTS (SELECT FROM users) THEN
        ANALYZE users, title_trackers, follow_counts, follows, episode_watches, watch_events, status_changes,
            endpoint_stats, endpoint_totals, told_episodes, borrowed_episodes, unguessed_books;
    END IF;
END
$$;
