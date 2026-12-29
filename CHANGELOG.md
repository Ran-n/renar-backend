<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/07/09 08:05:51.980396
+ Revised: 	2026/12/30 00:45:07.873884
-->

# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [0.38.0] - 2026-12-30

All of this but the first fix is about the Rust server.

### Added
- Added episodes that got out before their air date, for the accounts that turn on `shows_leaks` (`GET /auth/me`, `PATCH /auth/profile`), which is off for everybody at first. To them such an episode counts as out: it is next, it is counted, and it can be marked. Every other account goes by the official dates, and no answer tells it of a leak
- Added `leaked_at` to the episodes of `GET /catalog/{id}/seasons/{season}`, and `next_air_date` and `next_leaked` to every library entry
- Added two badges for watches tapped before the air date: Time Traveller (`time_traveller`), and Fresh from the Future (`fresh_from_the_future`) for those within 24 hours of the leak
- Added the periodic task `leak_check`, which looks for such episodes at OpenSubtitles and xREL, of the shows followed by accounts with the setting on. It only asks through a SOCKS5 proxy (`LEAKS_PROXY_URL`, `OPENSUBTITLES_API_KEY`, `XREL_ENABLED`), and does nothing without one
- Added the panel's page Leaks (`/leaks`), and the commands `leak-list`, `leak-open` and `leak-refuse`, to open, refuse, close and add them
- Added `shows_leaks` to the export of an account, and to what an import of one restores

### Changed
- Counted a tap within 24 hours of a leak for On air, Premiere night and Finale, as on the air day
- Kept an episode watched before its air date from others until it airs, however it was marked: in the feed, the library, the comments and the community's episode grades. Progress typed in beyond the episodes aired is shown to them as far as those go. An entry keeps the status and the date it had for them before that watch, also when its owner says that they watch it again or finished it. A level of On air or Binge that only such watches are enough for isn't on the shelf that others see until then

### Fixed
- Fixed the Python server refusing to start when `.env` held a setting that only the Rust server reads, such as `OPENSUBTITLES_API_KEY` or `SERVER_PORT`
- Fixed the date of a streak's level when a watch dated ahead was looked at before an earlier one of the same day: it said the later time
- Fixed the 422 when an episode that is marked already is marked or graded again before its air date

## [0.37.0] - 2026-12-29

### Added
- Added ten levels for On air, Binge, Premiere night, Finale and the daily streak, instead of bronze, silver and gold: Unranked, Wood, Iron, Bronze, Silver, Gold, Platinum, Emerald, Ruby and Diamond, each with new counts (`docs/badges-and-wrapped.md`)
- Added `top_tier` and `is_complete` to every earned badge: the highest level a show has episodes enough for, and whether its owner has all of its episodes aired so far. A notification says once that a level is complete
- Added `days` to `GET /badges/catalog` and to earned badges, and `next_days` to `GET /badges/progress`: from Gold up, a Binge is counted over 3 to 21 days
- Added `rank` to the badges of the daily streak, whose first milestones are now 3, 7, 14, 30, 60, 100, 200, 365, 730 and 1095 days

### Changed
- Counted watches imported from other services, and those from before Renar kept where a date comes from, for On air, Premiere night and Finale. They still count for no Binge, streak or year, and a Renar export imported back still gives no badge. When a show's episodes are fetched after the import, its watches are looked at again within minutes
- Turned the badges held into the highest level that their old count reaches (`0020_badge_ladder`). The first badge of Premiere night and of Finale takes two shows now, so the one for a single show is gone. The server reads everybody's history once more after the update, and tells nobody of what it finds
- Told only the highest of the levels that a badge reaches at once, and showed the full-screen card from Silver up
- Moved the place of a showcased badge to its better level when one is earned
- Ended `next_threshold` of `GET /badges/progress` at the highest level that the show has episodes enough for

## [0.36.0] - 2026-12-29

### Changed
- Changing an account's address needs its password every time, and a code when it has an authenticator: in `PATCH /auth/profile` and `POST /auth/change-unconfirmed-email-session` (`current_password` and `code`). Without them the answer is a 400, so app 0.32.0 and older can't change it
- One code is mailed for a change of address, to the new one. The first used to go to the present address, so whoever couldn't read that one could never leave it
- Changes of address that were waiting are called off by the update (`0019_one_code_to_move`), since they were begun without the password
- Another address for an account that never confirmed one replaces it at once from the profile too, and the code confirms it
- Updated the privacy policy, dated 29 December 2026: the notice that an account's address was changed is among the e-mails that Brevo sends

### Added
- Added a letter to the address an account had, once it has another. It doesn't name the new one, and doesn't go to an address that nobody ever confirmed

## [0.35.0] - 2026-12-28

All of this is about the Rust server, unless it says otherwise.

### Added
- Added the first changes of the database that only the Rust server knows (`renar-server migrate`). They need PostgreSQL's extension `pg_trgm`, which the owner of the database can add. Neither the Python server nor 0.34.0 starts on the database afterwards
- Added `GET /badges/streak/days`, the days behind the daily streak: for up to 42 days, how many lines of the diary each one has, whether it counts, and whether there is anything earlier
- Added a badge for a whole year, `year` (All year round), for a watch tapped in every one of its 12 months. It is given once the year is over and names the 6 titles watched most
- Gave the names of titles in the language of `lang` also in `GET /upcoming`, `/upcoming/history`, `/lists/{id}`, `/media/keys`, `/feed` and `/users/{id}/media`
- Added settings for the most open connections: `SERVER_MAX_CONNECTIONS` for callers and `DB_MAX_CONNECTIONS` for the database, 2,000 and 15 unless set
- Added `scripts/deploy/certbot-renar.timer`, which starts the renewal of the certificate every night
- Added a check on GitHub in which the released 0.34.0 updates itself to the current build, also to one that doesn't start (`rust/scripts/released_update_check.sh`)
- Added a search for known holes in the Rust crates (`cargo audit`) to `scripts/ci.sh`

### Changed
- Updated the privacy policy, dated 28 December 2026: what is kept with a mailed code and when an authenticator is turned on, for how long sign-in times, daily request counts, codes and names given up are kept, and that only the Windows app asks the forges for updates. Also what others see of a library, what is kept of an import, a report, a moderation decision and a paired phone, what notifications are for, and what Brevo, TMDB, the log files and the backups hold
- Named the Windows app and books at the start of the privacy policy and the terms, in both languages, which spoke of the phone and web apps and of films, series and anime
- Took the long dashes out of the privacy policy and the terms, in both languages. What they say is the same
- Ended every other session of an account when its authenticator is turned on. The device it was turned on with stays signed in
- Made a name that somebody gives up by changing it stay closed to others as long as a deleted account's, 30 days unless set otherwise. Its owner may take it back meanwhile, and an account keeps its last five
- Made two names that differ only by spaces count as the same. The update stops, and says the numbers of the accounts, if two of them would now have one name
- Let the search for people find a name written with look-alike letters, other spaces or invisible characters
- Limited mailed codes to 10 a day for an account and 8 for an address, also after a restart. Of those 8, an account that hasn't proven the address gets 3, and all accounts that want to move to it 3, so that strangers can't use up what its owner needs. A sign-up refused so makes no account
- Began to delete, every day in `title_gc`, pictures that nothing shows and picture files that the database doesn't know, and in `export_cleanup` export files that no export has. Those that a stopped server left stayed for good
- Limited bodies with pictures over 1 MB to sessions the database still knows, 2 at once from an account and 5 in all, for 3 minutes at most. Without a free place the answer is a 503 that says when to come back
- Limited an import to 100,000 titles, 20,000 comments and 6 hours. One that runs out of time says so and keeps what it has imported
- Let `EXEMPT_IPS` hold IP addresses only, in any of their forms, no ranges or names. An update says so before it stops the server
- Began to delete sign-ins and daily request counts after 400 days, and mailed codes a day after they expire. The panel says "Logins (400d)" and "Requests (400d)"
- Moved working badges out from the answer to a watch to right after it, from the new watches alone where that is enough, also when the server stops in between. The live event `badge_earned` tells the app as before
- Made finishing a series answer within 3 seconds: seasons its catalogue hasn't told by then are marked afterwards, also after a restart, unless the owner changes the status or takes a mark off meanwhile
- Limited to 3 seconds in all what adding a title, the list of a series' episodes and the history of releases wait for a catalogue. The rest is fetched afterwards, once for everybody
- Stopped asking TMDB or Open Library during an import after three questions in a row without an answer
- Spread a catalogue's change to a title over steps, within about 5 seconds. It held the accounts of everybody who has the title, for up to 101 s with 200,000 people
- Changed joining two titles to 250 entries at a time, and made work on very many rows give way to people's requests
- Sped up the place in the ranking (1.3 to 2.9 s became 47 to 140 ms) and the search for people (1 s became 2 to 85 ms), both with a million accounts
- Sped up lists of entries (90 ms became 4 for a page of 60), the search in a library (1.5 s became 25 ms with 20,000 titles), the feed (0.7 s became 50 ms for 500 accounts) and lists of people (5 s became 65 ms for 500)
- Sped up the diary (48 ms became 1.2 for a month of someone with 15,000 watches), the statistics (3.2 ms became 1.0 for 5,000 watches) and the badge Binge
- Stored the numbers of followers, followed accounts and people who have a title, and the calls of each route, instead of counting them each time
- Made the panel read comments, sign-ups, bans and legal notices by indexes. Counts of very many rows are estimated and say "about", the list of bans has the 500 newest and says when there are more, and the page of a route the 200 accounts that called it most
- Made a network have one ban only, and joined those that older versions stored
- Limited writing a title or a person to when it is new, changed or wasn't seen for a day, instead of each time an answer shows it, so people who open the same list don't wait for each other
- Changed the writing of request counts to every 5 seconds while few wait and otherwise every minute
- Moved the writing of the log to a thread of its own, so that no request waits for it. When lines come faster than the disk takes them, some are lost and the log says how many
- Made one request fetch the list of streaming services, while the others get the list there is. After a failure nobody asks TMDB for 30 seconds
- Limited the memory of TMDB's answers to 32 MiB
- Changed an import to write comments 200 at a time instead of all in one transaction
- Freed the deletion of an account from its time limit, and made it write each total once instead of once for every entry and watch
- Made a live event look up only the account it is for, instead of going through every open session
- Made the search for books without an edition read a list instead of every entry, and the clean-up of unused titles and people go on after its last batch
- Made `renar-update-recover.service` try every 2 minutes until the update is finished or undone. A server that is updated keeps its older unit, which gives up after 20 attempts, until `sudo /opt/renar/renar-server units --replace`
- Made `certbot-renar.service` renew in `/var/lib/renar/certs` and restart `renar-server`, for a server without the Python one
- Made `deploy-prod` refuse where the Rust server runs, before it changes anything
- Put the Rust server first in the README and the user guide, with what the update to 0.35.0 needs, the units to replace after it, how to go back to 0.34.0, how to restore a dump, and how to let people sign up
- Read translated names in lists from a column that PostgreSQL makes from the stored details (`0016_translated_names`), instead of unpacking the details of every title: 1.1 s became 21 ms for a library of 5,000 titles, and 1.4 s became 29 ms for a search among them
- Made a command that is called wrongly end with 2 also for `migrate`, `schema`, `units` and `update`, as the others do and the documents say. It was 1

### Removed
- Removed two indexes that repeated another (`ix_review_whitelist_user_id`, `ix_moderation_decision_reporters_decision_id`)
- Removed `rust/scripts/baseline.py` and `cross_check.py`, which compared the Rust server's database with the Python server's

### Fixed
- Made limits and bans take an IPv6 address by its first 64 bits everywhere, and an IPv4 address written as an IPv6 one as itself, so that changing address no longer gets around them. Older bans of an address hold for its network
- Stopped two accounts from having addresses that differ only by look-alike letters outside ASCII
- Made the sign-in, the panel and the commands read an e-mail address as the sign-up does, so that another spelling of its accents or the `xn--` form of its domain finds the account
- Closed names to letters that count as `@` (U+FF20, U+FE6B), with which a name could pass for an address at the sign-in
- Made "Email already taken" use up one of the three codes in five minutes, so that nobody can try addresses without end to learn who has an account
- Made renames count as checks of a username, and beginning to set an authenticator up and asking for a code while signed in as guesses
- Called off a change to an address that somebody else got meanwhile, with "Email already taken". Its codes went on being mailed there
- Made a sign-in to the panel start over when its authenticator is replaced or turned off after the code was checked
- Stopped strangers who know the number of a paired phone from keeping it from signing in or having its address banned
- Made requests from other sites' pages count before they are refused, and gave that refusal and the answers to preflights the security headers
- Stopped giving other origins CORS headers in the panel, so that a script on the web app's page can't read it
- Made several wrong secrets sent to `/svc/bans` at once count as one offence
- Took the values of `username`, `email`, `q` and `search` out of the request log, and the names of accounts out of the lines about what is done in the panel
- Made logs over 30 days old go at the start and every day, those of errors too. They stayed while nothing was written
- Stopped warning, with **Trust X-Forwarded-For** on, of every visitor that a proxy on the same computer names. The user guide no longer asks to turn it on there
- Made episodes that TMDB no longer lists leave their series, so that it can be finished. What people watched of them stays in their history
- Made a series known from TheTVDB have only TMDB's list of episodes once it has its TMDB number and TMDB has answered for every season, all at once, instead of both together. After a try in vain TMDB is asked for all of them again 6 hours later
- Made a series that was finished while it had TheTVDB's list get its episodes marked once TMDB's own list is there. They were marked in both ways of numbering, for good
- Reopened a finished series when its owner takes the mark off an episode, also when they have marks on others that its catalogue no longer lists
- Dropped the details, credits and seasons of a title's old TMDB number when it gets another, loses it or is joined to another title
- Stopped taking an old copy of a season, given while TMDB is away, for the whole season
- Stopped offering specials as the next episode to watch, and made it be found also when the last one watched isn't in the list
- Let an episode be marked on the day it airs by the caller's clock (`X-UTC-Offset`), not only once that day begins in UTC, and counted the season and the series complete by that same day
- Judged whether somebody else's streak goes on by the clock of their newest watch, the same for everyone who looks. It went by the clock of whoever looked
- Stopped an import of a Renar export from putting a title without a number into the entry of another one of the same name that the file also has. An export gives a series' number at TheTVDB too (`other_ref`), and an import finds it by that
- Made an import go on after one picture or one edition of a book that didn't come: it asks again, and stops after three in a row
- Kept an export that is asked for at the moment the daily clean-up deletes the last one
- Ended the deadlock between deleting a reply and its whole thread at the same moment
- Ended the deadlock between adding a title and linking another entry of the same account to it, or suspending the account, at the same moment
- Stopped telling again of a new episode to whoever deleted its notice
- Made a film that was graded before it was watched have its first watch when its owner starts or finishes it. It kept the day of the grade, which no streak or badge counts
- Made watches of imported and dropped entries without a last date count in the diary and the streak
- Stopped an import of TV Time's from counting specials and episodes still to air among those to watch, which kept finished series unfinished
- Made a watch dated in the future in an imported file pass for one without a date, so that its title doesn't stay on top of Home until that day
- Stopped an import as soon as its account is banned
- Made an import that is broken off leave each series with its episodes counted, its status and the date it was last watched. A restart, an error or a ban left them at 0 episodes, and importing the file again didn't help: now it mends those too
- Made a film that was graded before an import of TV Time's says it was watched get its watch together with its status, so that an error between the two no longer leaves it at the day of the grade
- Made an import of TV Time's that fails halfway tell how many series it had imported and which names nobody knew
- Stopped an import and a relink, a grade or a suspension of the same account at the same moment from blocking each other, which ended one of them with an error
- Stopped a list of the catalogue from failing, or making a suspension fail, when both write to the same titles at once
- Let an account import again after an import whose sender hung up at its start
- Made the account's other apps hear when an import ends, also halfway, and of the profile it changes
- Mended the watch time of accounts that mark an episode at the moment its length changes, which stayed wrong
- Raised the most watches, changes of status and calls that can be counted, which was 2,147 million
- Stopped using up a title's number each time a known title is shown
- Ended the deadlocks between suspensions, refreshes of titles, counts of calls, grades, imports and the deletion of accounts that happen at the same moment
- Stopped looking a book up by its ISBN from failing when two books are joined at that moment
- Made the deletion of an account in the panel go on to its end when the page is closed. Its export and pictures stayed on the disk
- Stopped a change of a picture whose caller hung up, two changes of a profile at once, and a change refused for its mailed codes from leaving a picture on the disk
- Made the sending of the legal notices pass over an account that is being deleted, instead of ending there for everybody after it
- Made deleting an account work also when one of its comments is being answered at that moment. The answer stays
- Made titles that nobody has go also when they once had grades of episodes
- Stopped a book whose edition can't be stored from holding up the others
- Made a chore of the server that a mistake (panic) ends, such as counting calls, begin again after 10 seconds instead of at the next start
- Stopped holding a database connection, or an invite, while a password or a code is hashed
- Made a periodic task follow its switch and interval within 5 seconds. It could take up to a week
- Stopped counting dislikes and suspended accounts in the "Likes" of the panel's list of comments
- Made a title's page name its poster with `https` behind a proxy such as Cloudflare, so that chats show it
- Made a title's page show its stored name also without a TMDB key, instead of a 503. A page with only the name because TMDB is away isn't kept for an hour any more
- Refused `nan` as a side of a picture's crop, with a 422
- Limited validation errors to the start of an input over 1 KB, and to 100 problems
- Made `renar-server migrate` and `schema` answer `--help` and refuse anything else. `migrate --help` changed the database
- Made the message about an update that couldn't be undone name the unit that ends it, and let `sudo renar update --recover` start that unit. The command `renar` does so once `units --replace` has renewed it
- Corrected the message about the retired admin login, which now names `/etc/renar/renar.env` and `renar admin-grant`
- Gave the logos of streaming platforms from this server (`/images/artwork/{id}`), like every other picture. `GET /streaming/providers` named TMDB's host, which readers' devices then asked, and the new app showed no logo
- Kept two films of one name in a TV Time export apart by their year. "Dune" of 1984 and of 2021 became one, with the watches of both
- Made the daily search for editions pass a book that Open Library fails on, and look for it again after all the others (`0018_books_put_off`). One such book ended every run where it began. That search and the refresh of links stop after three failures in a row
- Made publishing the same app release again put its file back when that is gone or cut short. It answered that all was well
- Made publishing and deleting an app release go on to their end when the caller hangs up, which left a file without its release
- Wrote app releases and pictures down to the disk before the database names them, so that a power cut leaves no empty file
- Stopped a change that links an entry to a catalogue title from linking it when the edition or ISBN in the same request is refused
- Ended two more deadlocks: between an import's comments and the deletion of a thread or of unused titles, and between two books or films whose links make the same new titles
- Put `SERVER_HOST`, `SERVER_PORT` and `UPDATE_DIR` in `.env.example`, and said that sign-ups are refused without a Turnstile key unless the check is off
- Made the nightly backup (`renar-backup`) say at its start that `b3sum` is missing, delete old dumps also on a night that fails, and never delete the newest
- Stopped the nightly renewal of the certificate from starting a server that an update has stopped, in the middle of its dump. Who has installed `certbot-renar.service` installs it again (`docs/user-guide.md`)
- Made rows of one film in a TV Time export one film also when their years differ, and took a year that no film can have, such as `0001`, for none. The import could add another film of that name
- Made a watch in a TV Time export with the date `0001-01-01` pass for one without a date
- Made the refresh of links stop after three failures in a row also when it is TMDB that gives no answer, and say that it failed
- Made the panel name `sudo renar` and `/etc/renar/renar.env` in its advice. It named commands and a file that only the Python server has
- Stopped showing moderators links and buttons of the panel that they may not use: "Delete…" in the list of users, "Ban…" for an account with a role, and the callers of a route
- Made the tables of the panel sortable, and its daily charts readable, with the keyboard
- Settled the folder of a new picture or export on the disk too, so that a power cut doesn't lose the file after the database names it
- Began to delete, at the start, the parts of app releases that a killed server left in `app-releases/`. They stayed for good
- Kept the file of an app release that is published while the same one is deleted, or whose publication the database stored without its answer arriving
- Left people's exports and the files of imports out of the copy that `backup-pull` makes. It kept an export on the operator's computer for up to 14 days after it was deleted; those copied before go within 14 days
- Made two grants of premium at the same moment both count
- Ended a deadlock between turning the confirmation of addresses off and other changes of several accounts
- Completed the data safety audit, which now has every table with something of a person
- Gave the database tests 30 seconds for a statement instead of one, and for a connection instead of five, so that they pass on a busy computer
- Stopped a send of the legal notices from trying every account when no mail service is set up or it refuses 20 letters in a row. The page says why it stopped, and the next send begins with the accounts it had not come to
- Left out a poster address that belongs to a catalogue but isn't a picture the server can show, when a title is added. The title stayed without a poster for everyone
- Gave the tests of the Python server's 7z reader two minutes instead of one, since a busy PC took longer to start the process

## [0.34.0] - 2026-12-27

### Added
- The Rust server gives every title a page that anyone can open, `GET /t/{title_id}`: its poster, what it is about and where to get Renar, in the reader's language. Links shared from the app lead to it, and chats show its poster and name. An address may open 600 an hour

### Fixed
- Two tests of the Rust server no longer fail on a busy computer: one stopped at the first slow connection to PostgreSQL, the other counted the time of a thousand uploads together

## [0.33.2] - 2026-12-27

### Fixed
- The Rust server fetches Explore's two lists of books at its start and every 5 hours, so nobody waits up to 6 seconds for Open Library

## [0.33.1] - 2026-12-26

### Changed
- The checks before a push run on PostgreSQL 17, the version of the real server, also where a newer one is installed
- `backup-pull` fetches the pictures from the Rust server's folder, `/var/lib/renar/media`, where the real server keeps them now

### Fixed
- The Rust server sends the end of an answer at once: a picture took 40 ms longer than it had to
- The Rust server no longer lets PostgreSQL compile statements before they run, which took 50 ms on profiles, followers, following, blocked people and the search for people

## [0.33.0] - 2026-12-26

### Added
- Library entries and the feed tell how many regular episodes of a show have aired (`episodes_aired`) and how many of those are left to watch (`episodes_left`), both null when its episodes aren't known
- `GET /media/keys` also gives each entry's id, status, episode counts and, for a book, pages read and in all
- The Rust server tells how many episodes of a show have aired and how many are left to watch, in every entry, the feed and `GET /media/keys`, which also has each entry's id, status and pages; the season totals count aired episodes only. The recorded answers of the entries, the feed and the keys, and of the panel's settings page (its `loaded` field), are the Python server's of today
- The start of the Rust server that will replace this one (`rust/`, `docs/rust-server.md`): settings, logging, the database and its schema, the guard, and the routes for health and version, signing in (password and authenticator code) and the current account. Tokens, challenges and password hashes work on either server, and its tests repeat 291 requests recorded from the Python server and compare every answer. Nothing uses it yet
- The Rust server has every route of `/auth` (signing up, confirming an address, the authenticator, the profile, the password, deleting an account) and serves uploaded pictures; the 158 recorded cases of accounts get the same answers
- The Rust server has every route of `/catalog` and `/streaming`: it searches TMDB, Open Library and Wikidata, fills in episodes from TheTVDB, keeps their answers as the Python server does, and gives the same answer to the 97 recorded cases
- The Rust server adds titles to a library (`POST /media`) and reads an entry back (`GET /media/{item_id}`)
- The Rust server has the routes between accounts: profiles, following, blocking and the feed, reviews, comments, reactions, reports, notifications and the live event stream
- A test of the Rust server can hold a connection whose answer doesn't end
- Tests of the Rust server check who sees whose colours, blocked accounts and notifications
- The Rust server's areas share one statement that reads library entries with their titles
- The Rust server has the whole library (`/media`, without reviews), `/lists`, `/upcoming` and `/diary`: entries, episodes and seasons, rewatches, dates, places, grades and custom pictures, with the same answer to all recorded cases of the library and of lists and to the diary and upcoming cases of the statistics. Tests of its own cover what the cases do not reach: other people's entries and lists, two requests at once, limits, unaired episodes, the diary's days and a catalogue that is away
- The Rust server's database layer works out the home page's watch order, dates and re-dates watches as the Python server does, and reads and writes an entry's status history, which its imports will build on
- The Rust server can refuse the members a request body does not take, with the Python server's answer
- `docs/rust-server.md` splits what the Rust server still lacks into six areas that can be ported at the same time, each with its routes, Python files, recorded cases and the shared modules it uses, and lists every known difference from the Python server
- The Rust server's guard and tokens know the panel: the session of its cookie, signed as the Python server signs it, and budgets of wrong guesses for its sign-in, which an admin can clear
- The Rust server checks that a request for the panel came through Cloudflare Access (signature, audience, issuer and time, with keys it fetches again when they change), and serves the panel only at `ADMIN_PATH`
- The Rust server can delete an account with everything of its, as the Python server does: a comment that others answered stays as an empty placeholder
- The Rust server has the frame of the admin panel: signing in with a password and an authenticator code, sessions that end with a changed password or role, what each role may open, recovery codes, paired phones and the first page
- An admin of the Rust server can lift the ban of an address with its strikes, and check a name against the ones held back after a deletion
- The Rust server's panel lists the accounts and changes them: names, addresses, passwords, premium, the check mark, bans and deletion, which the last admin is kept from
- The Rust server has moderation: comments, reports and banned addresses, a recorded decision with its reason for each measure, and the letters about it in the reader's language, which can be sent again when they failed
- The Rust server can write a form's file to disk as it arrives, and takes a body over 20 MB only for an import and for the upload of an app release
- The Rust server's panel has its other pages: site settings, premium perks, periodic tasks, invite codes, legal notices, app releases and usage
- What an admin does in the Rust server's panel can be done without a request too, by whoever is named, so that the operator's commands can do the same
- Tests of the Rust server's panel check what its log says and never says, that its cookie is `Secure` behind HTTPS, and which origins may send it a form
- `renar-contract-server` runs the Rust server for `tests/contract/check.py`, on a scratch database and with its test-only routes, which the ordinary server can't have
- `scripts/ci.sh` checks the Rust server too: format, lint and tests, and in `full` that its schema is the one the migrations make
- `tests/contract/` holds the server's answers to 1,066 requests, a recorder that writes them again and a checker that compares any other server with them, so the Rust server can be shown to answer the same. Its test-only routes exist on the recorder's own server and nowhere else
- The Rust server has the statistics and the ranking (`GET /stats`, `/stats/ranking`), with the numbers the Python server gives for the same rows
- The Rust server has the badges (`/badges`, `GET /users/{user_id}/badges`): a saved watch earns them at once, with the same awards, notifications and streak as the Python server
- The Rust server has every route of `/premium` and `/svc`, so the website's bans and its own are one list
- The Rust server serves the newest app release and its download, which resumes where it broke off (`/app-releases`)
- `docs/rust-server.md` says what other areas call of the statistics area, and what it left for them to bring
- Tests show that what `/svc` bans is refused at once by the Rust server, and that its newest release has the fields the Python server gives
- The Rust server finds a film or series at TMDB by a name another app wrote (a year at its end, spaces inside a Japanese name, a slip of the keyboard), as the Python server's importers do
- The Rust server can end every open session of `/events` at once, so a stop doesn't wait for readers that never go
- The Rust server's logging can leave out the daily files, for a command that runs beside the server
- The Rust server's database layer deletes an account with everything of its, and leaves a placeholder where others answered a comment
- The Rust server has the eleven periodic tasks, with the same intervals, order and run records as the Python server: new episodes, episode history, film dates, details, unmatched titles, editions, adaptations, and the clean-up of titles, exports and accounts
- The Rust server's database layer locks, takes and lists the panel's roles, puts an address on the testers' list or takes it off, and counts what every account holds
- The Rust server has the commands `admin-unban`, `app-release-list`, `app-release-delete`, `badge-backfill`, `site-task`, `site-task-interval` and `tester-list`, with the arguments and words of the Python ones
- The Rust server's panel gives and takes roles, resets an authenticator and makes an account for whoever is named, without a page: only the operator's commands do these. An admin is always left, also when two are taken away at the same moment (a banned one counts, as on the Python server)
- The Rust server has the rest of the operator's commands (`admin-*`, `user-*`, `tester-*`, `comment-*`, `review-*`, `profile-dismiss`, `decision-resend`, `invite-*`, `site-setting`, `site-premium`, `legal-notices-send`), with the options, words and exit codes of the Python ones. A password is typed unseen, piped or made, and never logged
- `renar-server` does the periodic tasks, speaks HTTPS when `certs` has a certificate (and doesn't start with one it can't use), and does a command when its name comes first (`renar-server site-task title_gc off`)
- The Rust server can ask GitHub and GitLab for the newest release and compares what they say
- `scripts/ci.sh` checks the Rust server against the recorded contract, every area at once in about a minute
- The Rust server can take a form with a large file straight to the disk, holding no more than a piece of it in memory, and let a banned account through where a route says so
- The Rust server's account and statistics areas read an account's settings back from an export, by the rules a request is held to
- The Rust server imports Renar's own exports and TV Time's and makes exports (`/import`, `/export`), with the same answer to the 30 recorded cases. Either server reads the other's exports
- The Rust server reads an uploaded archive with limits on its size, on what it unpacks to and on how many files and values it holds, within a minute, one archive at a time and in little memory; `docs/design-decisions.md` says why that needs no process of its own
- What interrupted imports and exports left on the disk is deleted when the Rust server starts
- Tests of the Rust server send it archives made to do harm: ones that unpack to far more than they are, name a file twice or lead out of the archive, and a good one with each of its bytes changed
- A test shows that the Rust server's clean-up keeps an export its owner asked for again meanwhile
- GitHub checks the Rust server on Linux for pull requests and by hand: lint, tests, the shipped build and a clean stop
- The Rust server's client for outside services takes an answer in pieces, so a file larger than the memory can go straight to the disk, and has a form for asking the server on the same computer
- `renar-server migrate` brings an older database up to date: every missing change in one transaction, after the ownership check alembic makes, with the revision kept in alembic's table. The server refuses an older database and names the command
- The Rust server can download a release's program, only when one of the two release keys signed its version, name and content
- `renar-backend-sign` signs and verifies the Rust server's program too (`renar-server-<version>-linux-x86_64`)
- `renar-server update` installs the newest signed release of the Rust server: it checks the signature, the room on the disk and the database, dumps the database, swaps the program, and waits for the new version to answer. When anything fails, or it is cut off, the program and the database from before come back
- `renar-server units` installs the systemd files that run and update the Rust server, which come in the program, and keeps the ones somebody changed
- The Rust server's panel has the page of server updates (`/admin/update`): what runs, what is newest, how the last update went, and a button that asks the updater for the newest release
- The user guide says how to install the Rust server on Linux with systemd, update it, and mend an update that failed
- GitHub installs the Rust server with systemd and updates it for real on pull requests: a good release, a tampered one, one that breaks the database, and one during which the updater is killed
- Tests show that the Rust server's updater refuses to work where another account may write
- The Rust server listens at `SERVER_HOST` and `SERVER_PORT`, which its updater reads too
- The Rust server can use a database that takes only TLS connections (`sslmode=require`)
- The Rust server's updater runs PostgreSQL's programs as an account of their own (`renar-postgres`) that may write nowhere, and refuses client programs old enough to be made to run commands by a dump (CVE-2025-8714, CVE-2025-8715)
- The Rust server's updater refuses to start when it can't find the running server, puts nothing back before what the new version saved is kept, names that dump in the panel, believes only the service's own answer, and ends sessions that would hold it up
- GitHub's update of the Rust server also meets a database with TLS and a password, a server on another port, an old `pg_restore` and an impostor on the server's port
- What the Rust server's updater makes can't be opened by other accounts at any moment, also in a folder whose default ACL opens new files to everyone
- A test shows on Linux that a file the Rust server's updater makes takes the place of any other and is only its owner's
- `scripts/build_linux.sh` builds the Rust server's program for a release from a commit, inside WSL and without a network there, writes its `.b3`, and refuses a program that needs a glibc newer than 2.31. It replaces the recipe with zig in the development guide

### Changed
- `current_season_total_episodes` and `next_season_total_episodes` count the episodes that have aired, not every announced one, and never fewer than there are up to the one watched last or next
- The contract check has no list of what the Rust server can't answer yet: it answers every recorded request
- The Rust server's badge shelf asks the same lookup as the social pages whether an account may be seen
- The Rust server's routes can count an offence against an address and ban it, as its guard does
- The Rust server's parts can answer with an account exactly as `GET /auth/me` stores it
- The Rust server doesn't keep a season's episodes in memory once they are in the database
- What the Rust server lists of an app release can be read by its other parts, not only sent
- `docs/rust-server.md` says what of its owner's an import moves between two titles of one series, and what the Python server leaves
- `docs/rust-server.md` says how the Rust server does HTTPS, periodic tasks, commands and a stop, and which commands wait for the panel
- The user guide no longer says how long an invite code is: the Python and the Rust server make codes of different lengths

### Fixed
- Of two requests for an export at the same moment, the Rust server takes one
- The last admin who can sign in keeps the role and the account: a banned admin no longer counts as another one, on both servers
- The settings page of the Rust server says which requests the development Turnstile keys answer, as the Python one does
- The recorded answer for the publisher's logo held a copy with Windows line endings; it now has the file as it is served
- The Rust server makes the folder of `ADMIN_KEY_FILE` when it makes the file, and logs a warning to back it up, as the Python server does
- The Rust server stops at once while apps listen to `/events`, and waits five seconds at most for the database
- `app-release-list` of the Rust server rounds large sizes as the Python one does
- The Rust server answers an app release sent twice at the same moment as already published, not with 409
- The first page of the Rust server's panel has no "Server Update" tile, which led to a 404: how a compiled server is updated isn't decided yet
- A command of the Rust server asks for a confirmation on standard error, as the Python one does, so its result can go to a file
- Each test of the Rust server's updater has a database of its own, so none can end the sessions of another; the tests' account needs the right to make databases (`ALTER ROLE reska CREATEDB`)
- The Rust server uses no TLS with a database on its own computer unless `DATABASE_URL` names an `sslmode`, so it connects again to a PostgreSQL with an X.509 v1 certificate or a `hostnossl` rule; a connection that fails over TLS names `?sslmode=`, and the updater's PostgreSQL programs make the same choice
- The Rust server's updater stops the server for a held schema only when a lock is what failed, not for any failure of the database
- The Rust server's updater ends every other session of the server's role in the database once the server is stopped, not only those that hold a lock at that moment
- The Rust server's panel names the dump of what a taken-back version left until the next update, with the 14 days it is kept, not only to the first admin who looks
- The user guide asks for PostgreSQL 15 or newer for the Rust server, and says who must be able to read the files `DATABASE_URL` names
- The Rust server's test of an upload that is cut off no longer fails when the server meets that upload late
- The Rust server's test of the time an upload may take sends one that trickles, so the rule for silent uploads can't answer first
- The Rust server's tests of what it logs no longer miss a line that another test reached first
- A TV Time import on the Rust server no longer lists a series twice that was in the list under its TheTVDB number alone
- A refused save of the site settings in the Rust server's panel shows the page again with the reason above it, as the Python one does, instead of a bare error. What was typed stays in the form, unless somebody else changed the settings meanwhile
- An invite code made by the Rust server never begins with `-` or `_`, and is two characters longer, so it is harder to guess. `invite-revoke` and the other `invite-*` commands took an older code that begins with `-` for an option; now they accept it
- The Rust server deletes the episode rating totals of nobody's grades when an import moves an account's things to another title, as the Python server does, so the title left behind can be cleaned up. A grade written at the same moment is kept
- Opening a season on the Rust server no longer writes its unchanged episodes again, and `GET /upcoming/history` always lists the episodes of one day in the order of their numbers

### Security
- The Rust server limits ordinary request bodies to 1 MB and 100,000 JSON values; the profile and the custom pictures of an entry take 20 MB, an import and an app package 210 MB, from someone who may send them. A route can set a larger limit of its own (`Route::long_bodies`)
- The Rust server reads JSON and lists the problems of a request without copying the body several times
- The Rust server counts sign-in attempts by a hash of the typed name, and answers a name of over 1,000 characters as one nobody has
- The Rust server finishes storing an offence or a ban also when the caller hangs up
- The Rust server reads stored pictures piece by piece while it sends them
- The Rust server looks at an account again, and holds it, before it finishes a sign-in, a change of password, a confirmation or a change of address, so of two requests at the same moment the second sees what the first did
- The Rust server decodes one picture at a time and holds no database connection meanwhile; one that needs over 200 MB in memory is refused as too large
- The Rust server uses one database connection, not two, to delete a picture nothing shows
- The Rust server keeps new catalogue pictures while they take under 5 GB together, 150 MB an hour from one address, and the disk has 3 GB free; beyond that it passes them on without keeping them. The panel's About card lists the crates this added
- In the panel of the Rust server, a new address ends the codes mailed to the one before, and a sign-in whose password changes before its code is given starts over
- The Rust server uses the development pair of Turnstile keys only for requests from its own computer
- The Rust server doesn't start when one of the two certificate files is missing or can't be found
- The Rust server limits open connections to 2,000, and to 200 from one address that is no known proxy; it closes those idle for 30 seconds, and those where nothing moves for 2 minutes
- While Cloudflare Access's keys couldn't be fetched, the Rust server asked for them for each request to the panel in turn, up to 10 seconds each; now it remembers a failure for 10 seconds, still lets nobody in unchecked, and goes on checking with the keys it has
- An import of the Rust server no longer reads the author ids of a Renar export: one could rename any known author for everybody
- The Rust server gives an imported comment dated in the future the time of the import, so it no longer stays above everybody else's (Renar and TV Time)
- A TV Time file can't turn a title others use into another series on the Rust server: it numbers a title only when nobody else has an entry, comment, review or list item on it, and otherwise moves only its owner's things to the numbered title. A series only TheTVDB knows gets its name and episodes from there by its number, never by the name in the file
- On the Rust server, the name an imported file gave a film, series or book known by its number lasts only until the details of TMDB or Open Library arrive: their name then replaces it for everybody
- `admin-reset-totp` of the Rust server also removes the account's paired phones, even without an authenticator, and a pairing code ends when the account's password, role or authenticator changes, also from a command
- The Rust server ends the upload of an import that isn't in after half an hour (408), so a few slow ones can't keep everybody else from importing
- The Rust server's site settings have minimums that keep everybody from being locked out, and the flood ban must be above the soft limit; a lower value that is stored already stays until it is changed. A settings page loaded before somebody else's change is refused (409) instead of undoing it
- Opening a book's page on the Rust server stores the name Open Library has for it, in place of what an imported file called it while Open Library was down; a book Open Library has no name for keeps its own instead of showing its id
- A TV Time file can no longer join two titles for everybody on the Rust server: when another title has the number already, only its owner's things move there, and that title gets no episodes, number or redirect from the file
- The Rust server no longer stores a TV Time file's TheTVDB number on a title it found by the file's name alone; the same file finds the title again by its name when TMDB doesn't answer
- Whoever adds a title by its name while an import on the Rust server gives that title a number gets a title of that name, not the series the import made of it
- The Rust server's daily search for unmatched titles looks for a series with a TheTVDB number only by that number and by the names TheTVDB has for it. It used the stored name too, which can come from anybody's import file, so a made-up file could get a series joined to a famous one for everybody

## [0.32.2] - 2026-12-26

### Fixed
- The last admin who can sign in keeps the role and the account: a banned admin no longer counts as another one
- Importing a Renar export no longer renames an author other readers' books share: the author ids in the file are ignored
- `admin-reset-totp` also removes the account's paired phones, even when it has no authenticator, so a lost phone can't open the panel any more
- A pairing code stops working when the account's password, role or authenticator changes, also when a command on the server changes it
- While Cloudflare Access's keys can't be fetched, panel requests are refused at once instead of waiting in line for one more failed fetch each: a failure is remembered for 10 seconds
- Imported comments dated in the future get the time of the import, so they no longer stay above everybody else's (Renar and TV Time)
- A TV Time file can't turn a title other accounts use into another series: it numbers a title only when nobody else has an entry, comment, review or list item on it and no other title has the number, never merges two titles, and otherwise moves only the importer's own things to the numbered title
- A TV Time row matched only by its name no longer stores the file's TheTVDB number on the title
- A series whose TheTVDB number is on a title with another TMDB number no longer fails on every TV Time import: it is stored without that number
- Somebody who adds a title by its name while an import gives it a number no longer ends up on the numbered series
- Moving one account's things to another title no longer loads everybody's reviews, list items and badges, and a title left without ratings can be cleaned up
- A TV Time row that reaches an entry by its name no longer stores its episodes on that entry's title when TheTVDB knows the title as another series
- The name an imported file gave a film, series or book known by its number lasts only until the catalogue's details arrive: TMDB's, TheTVDB's or Open Library's name then replaces it for everybody
- Opening a book's page replaces a name an import gave it while Open Library was down, and a work Open Library has no name for keeps the stored one instead of showing its id
- A changed site setting can no longer lock everybody out: the limits have sensible minimums (requests 60 and flood ban 120 a minute, sign-in requests 5 a minute, sign-in failures 3 per address and 5 per account, unknown paths 5, offenses 3) and the flood ban must be above the soft limit; a lower value already stored keeps working
- The Site Settings page warns that turning `X-Forwarded-For` off behind a proxy makes every visitor count as one address
- Two admins on the Site Settings page no longer undo each other's change: a save over settings changed since the page was loaded is refused
- A save the Site Settings page refuses for a limit too low, a wrong exempt address or a change made meanwhile shows the page with the reason above it instead of raw JSON
- A fresh checkout on Windows keeps the served copy of the publisher's logo byte for byte, as it did the original, so its test passes there
- The test that a self-update step takes its child processes with it no longer depends on how fast a busy computer kills them

## [0.32.1] - 2026-12-25

### Added
- Tests of their own for two paths only leftovers of other tests used to reach: a statement already being sent isn't queued again, and the strike clean-up waits out its interval
- The integration tests' server can give a show its episodes (`POST /_itest/set_episodes/{item_id}`), so a test has its next episode and season progress without TMDB
- `scripts/ci.sh` holds the checks that run before every push to `master`, the quickest first and up to the first failure, and `scripts/ci.sh full` the ones before a release
- `ruff` is locked at 0.12.3, so every machine lints with the same version

### Changed
- The sign-up check's page (`/auth/turnstile-widget/{id}`) can be shown inside another page, which the Rust app needs; every other page still refuses it
- The development guide says to give the full checks a throwaway database server, because the usual one slows to a crawl under them
- The tests no longer fail for being slow on a busy computer: Hypothesis's speed checks are off for all of them
- Every test starts without the marks an earlier one left in memory (`tests/_process_state.py`: open event streams, sends, imports and sign-in attempts in progress, the TVDB sign-in), so the order the tests run in no longer matters to them
- The tests wait up to two minutes for a database connection, a thread or a child process, so a busy computer no longer fails them; the server still gives up on a connection after 5 seconds
- The tests of the leftover sweep take turns, so one test worker no longer clears what another has just made
- The tests hash passwords at bcrypt's lowest cost, which halves the time a test takes to set up its users; the server's own cost is unchanged
- The plan for the wipe before 1.0 covers badges and streaks, and the plan for the terms notice covers the legal texts of 2026-12-23
- Limited ordinary request bodies to 1 MB; the profile and custom picture requests of a signed-in user keep 20 MB, imports and app releases their own limit
- Catalogue pictures are stored up to 150 MB an hour for one address and 5 GB in all, and never in the last 3 GB of the disk; past that they are still shown, only not stored
- The server works on one uploaded picture at a time, without holding a database connection meanwhile, and removes unused images one at a time
- `be` refuses to start when only one of the two certificate files is there, or when one can't be read; without either it still serves plain HTTP
- The dev pair of Turnstile keys answers only requests that come from the server's own machine to a listed dev host name

### Removed
- Renar is on GitHub and GitLab only: the links and badges to Codeberg are gone, and new versions no longer go there

### Fixed
- The sign-in attempt counters keep a hash of the name that was typed, and a name over 1000 characters is answered like an unknown one
- The panel's role check reads an account, comment, review or decision id the way the page itself does
- Requests that change an account at the same moment take turns: a confirmation code confirms only the address it was mailed to, also when an admin changes the address, and a sign-in going on while the password changes has to start again

## [0.32.0] - 2026-12-23

### Added
- `docs/badges-and-wrapped.md` holds the plan for badges and the yearly Wrapped, and the README says why admin replies carry `Cache-Control: no-transform`
- A Renar export brings back what it used to leave out: reviews (for a reviewer), lists, each entry's link and the date it was added, the date of a block, a chosen edition while Open Library is down, and the avatar, background, custom posters, backdrops and episode stills. The summary counts them (`lists`, `reviews`, `pictures` and their `_skipped`)
- Closed-test testers get premium for life and a tester mark (`is_tester` in every payload with a username) once they confirm the address they were invited with: `tester-add`, `tester-list` and `tester-remove` on the server. The privacy policy says so
- Adding a title records how many Renar users had it and its TMDB vote count at that moment (nothing shows them yet)
- Badges for watching: On air, Binge, Premiere night, Finale and the daily streak, in bronze, silver and gold, each announced by a notification. The shelf is public on the profile; tier progress and choosing which badges come first are premium. `badge-backfill` on the server awards what people had already earned, without telling them; a watch saved before it runs tells only what is new. The data export has them in `badges.json`, to keep: an import never gives a badge. Imported watches never count, and one account that fails does not stop the rest (new routes under `/badges`, and `GET /users/{id}/badges`)
- The tests cover badge progress over several shows, where a later show with a smaller count changes nothing
- `docs/user-guide.md` (installing, updating, backups, the admin panel, every command, troubleshooting), `docs/development.md` and `docs/api.md` hold what the README used to, and every document links to the others

### Changed
- The license is now PBL v2.1; earlier releases stay under v2.0
- Every list endpoint pages with `limit` (1-500, default 60) and `offset`, and says its page size in `X-Page-Size`: `GET /comments`, `/notifications`, `/feed` and `/users/{id}/media` had fixed pages of 100, 50, 50 and 100. `GET /media` refuses a `limit` over 500 (it was 2000). An app before 0.30.0 asks for no size, so it shows only the first 60 comments, titles of another library and upcoming entries: update the app
- `GET /upcoming` is paged the same way instead of answering the whole library at once
- Deleting an account keeps other people's replies: a comment they replied to stays as an empty placeholder (`user_id` and `username` null in `GET /comments`) until the last reply beneath it goes. The Terms and the privacy policy say so
- `alembic upgrade head` is needed: `comments.user_id` may be null (`5e2a9d74c1b8`), `media_items` gains `wanted_edition_id` (`8c3f1a6e2d97`), testers have their list and mark (`b41d7e29c5a0`), `media_items` and `titles` keep the counts at add (`2f7b9c4d1e65`), and badges have their tables (`6c1e8a3b5d92`)
- The reviewer whitelist check (`social/reviewers.py`) and the picture size limits (`media/image_utils.py`) moved out of the routes, for the import to share
- The README opens with what the server is and how to run your own; the technical detail moved to `docs/`

### Fixed
- A tapped watch in an imported Renar export comes in as an imported one, so an edited file can't earn badges
- The security scan passes again: the wording of a mistyped current password is no longer named like a password
- Adding an old, unused title in the moment the nightly cleanup runs no longer answers 404
- The test server's wiring test covers the route that marks a tester
- The test of several callers finding the streaming list expired at once no longer depends on how busy the machine is
- Adding a title, a finished show included, saves it with its first watch and rating, or not at all: a failure half-way used to leave an entry without them, and adding it again was refused

### Security
- Turning on an authenticator in the app asks for the account's password: `POST /auth/authenticator/begin` takes `current_password` with an access token (400 when it's wrong), so a stolen session alone can't lock the owner out. An app before 0.30.0 sends none, so it can no longer turn one on from Security: update the app

## [0.31.0] - 2026-12-23

### Added
- `uv run user-list` shows every account with its titles, reviews, comments, lists, sign-ins, last activity, role and state; `--unused` keeps only the accounts holding nothing and with no role

### Fixed
- The admin panel's Refresh button no longer shows e-mail addresses as "[email protected]": its pages send `Cache-Control: no-transform`, so Cloudflare's Email Address Obfuscation (decoded only on a full page load) leaves them alone

### Security
- `pytest -m security` allows Pillow's CVE-2026-137940 (a crash in `ImageMath` divide or modulo by -1) while no fixed Pillow exists: Renar never calls `ImageMath`. The scan fails again as soon as a fix is released, so Pillow gets upgraded then

## [0.30.0] - 2026-12-21

### Fixed
- `GET /catalog/search`, `/trending` and `/popular` answer `vote_average` and `vote_count` again, which 0.29.0 left out: Explore had no grade for a title nobody on Renar has rated

### Changed
- Where a watch happened is two separate facts: `screen` (tv, computer, tablet, phone, cinema) and the platform (`provider_id`), either or both; `place` is gone and recorded ones are converted (migration `4b7d1c92e6a0`). Exports are format 3
- `GET /streaming/providers` also lists TV channel, disc, file, pirated, Jellyfin, Emby, Kodi and other, marked `own` (Plex too)
- `GET /streaming/providers` answers from the stored services when TMDB is down, instead of a 502, with `X-Catalog-Partial: 1` so the app asks again later
- `GET /streaming/providers` takes `country` (repeatable) and lists the services offered there first; none is left out, and the country isn't stored
- A phone paired with the admin panel can do everything its admin can: it now also pairs other phones, makes recovery codes (both with an authenticator code) and sends legal notices; "It was me" on the new-phone notice works there too, with a code
- A moderator can't delete or dismiss reports on the comments and reviews of an admin or another moderator, nor send their decisions again (403), and no longer sees those buttons
- Book covers are sharp: a cover is never narrower than the size asked for (`w92` to `w185` get Open Library's 180-pixel cover, wider sizes the large one); the 40-pixel cover is no longer used

## [0.29.1] - 2026-12-15

### Fixed
- `POST /auth/change-unconfirmed-email` without a code, for an account with an authenticator, answers 401 `code_required` and costs the account no guess (the app can't know beforehand that a code is needed); a wrong code is still counted

## [0.29.0] - 2026-12-15

### Added
- Accounts can turn on an authenticator; the app's login then asks for its code, and admins must have one
- The dashboard's "New phone paired" notice has an "It was me" button: pressing it hides that phone's notice for good instead of showing it for a week. Only a sign-in with password and code gets the button, so a phone paired by someone else can't hide its own notice
- `GET /auth/username-available` tells the signup whether a username is free as it is typed, with its own per-address limit (60 a minute, set in the panel's Rate limits) that never uses up the sign-in and registration budget
- Server commands for every account action of the admin panel, run with `uv run` over SSH: `user-password`, `user-edit`, `user-delete`, `user-cancel-deletion` and `user-reset-onboarding`; the badges with `user-verify`, `user-unverify`, `user-verify-deny` and `user-premium`
- Server commands for moderation, recorded with `shell` as the moderator and their e-mails sent before they end: `user-ban`, `user-unban`, `user-review-whitelist` and `user-review-unwhitelist`; on reported content `comment-delete`, `comment-dismiss`, `review-delete`, `review-dismiss`, `profile-dismiss` and `decision-resend`
- Server commands for invite codes: `invite-create`, `invite-list`, `invite-revoke`, `invite-restore`, `invite-reset-uses`, `invite-restore-expiry` and `invite-delete`
- Server commands for the site: `site-setting` (list, show or change a setting with the Settings page's bounds), `site-task` and `site-task-interval`, `site-premium`, `legal-notices-send`, and `app-release-list` and `app-release-delete`. `user-delete`, `invite-delete` and `app-release-delete` ask for the name, code or id again (`--yes` for scripts); the README lists every command in one table
- Books as a media type (`book`), with authors, page count and pages read (plus the reader's own copy's page count, `edition_pages`, with `pages_total` and `progress_percent` in every entry); wrong-type progress fields answer 422
- `/catalog` endpoints for films, series and books: search (`/catalog/search?type=film|series|book&q=`), trending, popular and details by Renar `title_id`, with `/catalog/{title_id}/credits`, `/seasons/{n}`, `/artwork`, `/adaptations` and `/editions` (a book's editions, 50 at a time), and `/catalog/isbn/{isbn}`; pictures are served under `/images/` and stored once in the image store; adding a book by its catalog title fills its shared title, authors, pages and cover from Open Library
- Books in stats (`books_read`, `books_reading`, `pages_read`), the diary (`type: "book"`), lists, ratings and comments by `title_id`, `/media/keys`, the feed (`pages_read`, `page_count`) and `GET /media/by-title/{title_id}`; a book named by a film or show's title id, or a film or show by a book's, answers 422; the TMDB background tasks skip books
- Book ↔ film/series adaptation links from Wikidata: `GET /catalog/{title_id}/adaptations`, stored per pair (`title_adaptations`) and refreshed after 30 days, also by the daily `adaptations_refresh` task
- Book editions: each library book has the reader's edition (`edition` with `edition_id`, ISBNs, pages, publisher, year, language and `poster_url`, and `edition_source`), guessed in the app language when added (else in English, else none), picked with `edition_id` or named with an `isbn` on `POST /media` and `PATCH /media/{id}`; `GET /catalog/{title_id}/editions` lists them 50 at a time, the reader's language first, and `GET /catalog/isbn/{isbn}` finds a book by an ISBN-10 or ISBN-13; the edition's page count is the progress total unless `edition_pages` is set; books added while Open Library is down get their guess from the daily `book_edition_guess` task; the export carries each book's edition

### Changed
- On a title's comment thread, a commenter counts as having watched it when their library status is watching or completed (the status everyone can see), not from their private finished date
- Comments, reviews and list items refuse a title id whose title has another media type than the request's, with the same 422 "That title is of another media type" that `POST /media` answers
- The API names no suppliers: one `/catalog` router and Renar ids for every title. Clients name a title by its `title_id` (`/catalog/{title_id}`, `/media/by-title/{title_id}`, ratings, comments, lists, feed), and every image is served from `/images/` (`/images/titles/{id}/poster`, `/images/people/{id}`, `/images/artwork/{id}`, `/images/editions/{id}`, and `/images/covers/{id}` for a book search result's cover)
- Error messages name the catalog, not its supplier: "The film catalog is unavailable", "The book catalog is unavailable", "The image catalog is unavailable", "Adaptations are unavailable right now", "No book with that ISBN" and "Not found" replace the supplier-named texts
- `admin-reset-totp` clears any account's authenticator, with a role or not, and revoking a role keeps the account's authenticator and recovery codes
- Usernames that differ only by letter case, surrounding spaces or look-alike letters (a Cyrillic "а" for a Latin "a", "0" for "o") count as the same name: signup and both renames refuse them, the 30-day cooldown of a released name covers them, and sign-in accepts any case. A new name is trimmed, and one with invisible characters or mixed alphabets (Latin with Cyrillic or Greek) is refused. The upgrade stops and lists any existing accounts that already clash, to be renamed in the panel first
- Request counting no longer writes to the database on every request: the counts are kept in memory and written every 5 seconds in one transaction, and once more at shutdown (500 simultaneous anonymous requests: p95 from about 290 ms to about 210 ms)
- Git-checkout updates move only to a release, and only once its tag holds exactly the files of the signed release tarball (signature and BLAKE3 checked first); the update check reads GitHub and GitLab, offers nothing while they disagree, and lets one decide when the other is down. `UPDATE_FEEDS` (a list) replaces `UPDATE_RELEASE_URL`, which is now ignored with a warning
- Database statements of a request are cancelled after 30 seconds and a transaction left idle for 10 minutes is ended (`DB_STATEMENT_TIMEOUT_S`, `DB_IDLE_TRANSACTION_TIMEOUT_S`); the request answers 503 "The server is busy, please try again" instead of holding a connection, and background jobs keep running without a limit
- Every film, series and book has a Renar id from the moment it appears in search, trending, popular or details; a merged title's old id redirects to the one that replaced it, and stub titles nobody has kept are cleaned up daily after 30 days unseen, as are people no title links and no answer has named for 30 days
- Streaks count a day with a finished film (or a rewatch), as they count watched episodes and finished books
- The privacy policy lists Open Library and Wikidata among the services Renar's server asks, and describes the books tracked, the ISBN sent to Open Library, the barcode camera (read on the phone, nothing sent but the ISBN), the desktop app's update checks straight to GitHub and GitLab, and how the authenticator secret and recovery codes are kept (updated 13 December 2026)
- Exports name titles without a supplier: `{"source": "films"|"series"|"books", "ref", "title", "year"}` (a book's and editions' `ref` is its Open Library id), and every export carries a `manifest.json` of format version 2. Exports can't be read by older versions: an export without that manifest, or of another version, is refused with "This export is from an older version of Renar and can't be imported"

- `GET /lists` and `GET /users/blocked` are paged like the follow lists (`limit` 1-500, default 60, and `offset`)
- A comment thread page holds at most 1,000 replies, oldest first, after its top-level comments
- `GET /media/ratings`, `GET /comments` and `GET /media/reviews` answer 422 "That title is of another media type" for a title id of another media type, as the writes do
- A comment on a film or book takes no season or episode, and a show comment names both or neither (422 otherwise)
- `PATCH /media/{id}` with `title_id: null` is refused (422) instead of ignored
- Marking where a watch happened answers 404 for a watch never made before any streaming-service lookup, so an unknown service on an unwatched episode is 404, no longer 422
- The first view of a film or series creates at most 5 new adaptation titles; titles already in the catalog link at once and the rest are filled in the background right after
- Pictures served by id (`/images/titles/…`, people, editions, stills, covers) may be cached for an hour instead of a year, so a changed poster shows within the hour; `/images/{hash}` stays cached for good. Picture downloads from the catalogs stop past 6 MB, and stored PNG and WebP pictures are served with their own type
- A book in the catalog whose Open Library work was merged into another becomes that work's title, with a redirect from the old id, and keeps the library entries
- The admin panel shows a new invite code once on the page; it is no longer in the page address
- An app sign-in code challenge can be used once; a second use asks to sign in again
- Phone sign-in: a phone keeps only its newest 5 pending challenges, so one phone can't fill the store for every other
- The admin panel, behind a TLS proxy with `TRUST_PROXY_HEADERS` on, takes the scheme from `X-Forwarded-Proto` for its origin check, its cookies and the pairing address
- Release wheels no longer include the test-only fake services (the signed source release keeps them, so a git update can still check its tag)
- The test database URL can be set with `RENAR_TEST_DATABASE_URL`; the environment reference lists the operator and test-only variables
- Moderation decisions record the new name of a username reset (`moderation_decisions.new_username`, migration `d5d8c47c1d0b`)
- A library entry's private notes hold at most 10,000 characters: longer `notes` on `POST /media` or `PATCH /media/{id}` answer 422, and an import cuts them to that length
- `POST /auth/change-unconfirmed-email` asks for the authenticator `code` too when the account has one (401 "Wrong authenticator code" without it), so the password alone can't rewrite that account's address
- `GET /users/search` lists its 20 matches in a stable order, the shortest names first, instead of the database's order

### Removed
- The supplier-named routes: `/tmdb/*` and `/media/by_tmdb`. No aliases or redirects: the catalog replaces them with `/catalog/*` (search, trending, popular, details, credits, seasons, artwork, stills, adaptations, editions, `/catalog/isbn/{isbn}`), `/images/*` and `/media/by-title/{title_id}`
- Supplier-named fields in responses and requests (`tmdb_id` and the `*_source_url` fields): ids are Renar ids (`title_id`, `edition_id`, `artwork_id`, `id` in catalog answers)

### Fixed
- A TV Time import no longer holds a list's lock while it looks up the titles of the list's items, so the user's own add to that list is no longer stuck behind the import and timed out
- A TV Time list whose name falls back to its creation date no longer fails the whole import when that date text holds a NUL character
- A TV Time import matches a comment reply to its parent within the same comment file, so a reply is no longer filed under a comment from another file that has the same number
- A TV Time export whose first header cell starts with a byte-order mark is read with all its columns, instead of being refused as damaged
- A Renar import keeps one first watch per film or episode: a file's further first watch is stored as a rewatch, so the date of the first watch no longer depends on the order of the file's rows
- Deleting a list takes the same lock as adding to it, so an add landing at that moment no longer turns the delete into a server error
- An event stream that keeps receiving events still closes within 5 minutes of its session ending (a ban, a new password, a deleted account); before, only a quiet stream checked
- The update check reads a GitLab release whose `_links` isn't an object as having no page, instead of failing the Server Update page
- Deleting a suspended account, or one whose review rights were withdrawn, ends that measure, so its moderation decision is purged 6 months later as the privacy policy says; before, it stayed open for good
- A release tag or a TheTVDB year written with a non-ASCII digit ("²") is refused or treated as missing, instead of failing the update check or the import row
- The admin sign-in's permanent ban whose database write fails no longer turns the failed sign-in into a server error (the in-memory ban holds)
- The sign-in failure counters lose no attempt when the guard trims them under heavy scanning
- Adding to a list deleted a moment earlier answers 404 instead of a server error, and a TV Time import whose list the user deleted meanwhile counts it as an error and goes on
- Marking a show completed with a rating takes the entry's lock again before the rating, since syncing its episodes commits: two such requests at once no longer both write the show's first watch
- Two requests that wait on each other's rows (Postgres ends one, `deadlock detected`) or a serialization failure answer 503 "try again" instead of a server error
- A Renar import restores each follow as the app's follow does, under the pair's lock: a block made in the app during the import, or a suspended account, is no longer followed across, and an account deleted meanwhile is skipped instead of failing the import
- A TV Time row whose TMDB match merges its title into one the user also tracks keeps the user's surviving entry: the run no longer ends "internal error" on the entry the merge dropped
- A TV Time list show whose TheTVDB id a title already holds (TVDB-only, from an earlier import) takes that title over instead of adding a second one for the same show
- A data export the user re-requests while the purge of the expired one is running keeps its fresh file and job: the purge re-checks the job under its row lock before it deletes anything
- A follow the user makes in the app during a Renar import no longer fails the whole import on the duplicate follow: the import keeps it and counts it as an existing follow
- A PATCH that sets an entry watching or completed while another request sets it too, or deletes it, takes the entry's lock before it reads or writes the watch events: no second first-watch event, and a deleted entry answers 404 instead of a 500
- A rewatch takes the entry's lock before its reads: a concurrent unmark can no longer leave a rewatch on an unwatched episode, and a delete meanwhile answers 404 instead of a 500
- Unmarking the last watched episode of a show clears its current season and episode instead of keeping the removed episode's position; a position typed in by hand with no episode rows is untouched
- A completed entry on a still-airing show with nothing counted goes back to watching, not want_to_watch, when a TMDB refresh changes the show's status
- A season grade takes the entry's lock before its completeness check, so a concurrent unwatch can't grade an incomplete season; an entry deleted meanwhile answers 404 instead of a 500
- Following a user deleted between the check and the write answers 404 instead of a 500
- A list rename or item add, and a poster or backdrop set or clear, whose row a concurrent request deleted right before its re-read answer 404 instead of a 500
- A title the catalog doesn't know is trimmed, and a blank one is refused (422) when adding to the library, a list or a comment thread, instead of every blank name sharing one title
- A year or runtime from TheTVDB or TMDB past any real one is treated as missing instead of failing on the database column; a season answer of the wrong shape is a missing episode still (404), not a server error
- The admin login's `next` refuses a target with a line break or other control character, which could not go into the redirect
- An address a trusted proxy forwards is read in its canonical form, the one bans and exempt addresses are stored in
- `decision-resend` reports the statement's status after the send, not the copy read before it
- A TV Time import matches a title by its TMDB or TVDB id only: a remake with the same name ("Dune" 1984 and 2021) is a new entry, not merged into the user's existing one with its watches, rating and episodes. A name matches a title that has no id (an earlier unmatched import, healed when TMDB later resolves it); a film row TMDB can't match joins the tracked title of the same name rather than adding it twice
- A TV Time import no longer fails when a special episode is already watched on a tracked show: it is not inserted twice. A special that cannot be attached is counted as an error and the run goes on
- A TV Time movie that is not watched is no longer recorded as a watched episode when its name splits into show and episode; a show row is attached as a special only when the export holds episode watches of that show
- A TV Time rewatch count ignores the first watch, so a rewatch the export records is imported; a rewatch that adds an episode updates the show's episode count, current position and completion
- A TV Time show whose TMDB match has the same TVDB id as a title from an earlier TVDB-fallback import takes over that title instead of failing its row
- A TV Time list item whose title collides twice is counted as an error and the rest of the list is imported
- A TV Time episode name matches its exact name first; a name shorter than 8 characters is found only when it matches exactly, so "Pilot" no longer picks "Pilot Season"
- A TV Time show row with no name is counted as skipped, not left out of the summary
- A Renar-export comment whose season and episode do not fit its title (an episode on a film or book, a season without an episode) is skipped and counted, with its replies, as the live comment API refuses it
- The data export download streams the file its request opened: a purge that removes the file after the readiness check answers 404 instead of 500. Downloads no longer support HTTP range requests
- A failed export removes its file at once (a build that wrote its archive and then failed, or a re-request that failed after the old export expired), and the purge removes a failed export job and its file one window after it was queued
- The web account-deletion page (the one Google Play links to) can be submitted from a browser: it sent `Referrer-Policy: no-referrer`, so its form posted `Origin: null` and was refused with 403
- Proving a new e-mail address with real codes clears the "confirmation bypassed" mark an account got while confirmation was off
- `admin-unban`, `admin-list` and the role and authenticator commands print one line and exit 1 on a database error, instead of a traceback
- A honeypot or repeated-offence ban whose database write fails still answers the request as usual (the in-memory ban holds and the failure is logged), instead of a server error
- A row deleted by a concurrent request (a double tap, a second tab) no longer answers 500 when another request then updates it: the update answers 404 `{"detail": "Not found"}`, logged at INFO. A delete that loses the same race still answers 204
- `GET /users/{id}`, `POST`/`DELETE /users/{id}/follow`, `POST`/`DELETE /users/{id}/report`, `GET /users/{id}/following|followers|media` answer 422 for an id outside the integer range (or zero) instead of a 500 from the database
- A TMDB refresh no longer demotes a user's own completion of an ended show that has no episodes counted yet to "want to watch"; unmarking the last episode still undoes an auto-promotion
- A TMDB 404 for a title's old id no longer clears the id a relink set during the same scan, so the new match survives
- `GET /diary` no longer answers 500 when an entry is deleted between its two reads; the entry is left out, with its episodes' names
- `GET /comments` no longer answers 500 when a top-level comment is deleted while its thread is read; the comment is left out
- `GET /users/{id}/following|followers` no longer answers 500 when a listed account is deleted while the list is read; the account is left out
- Clearing the edition of a book with no Open Library work (`PATCH /media/{id}` with `"edition_id": null`) works instead of answering 422 "That edition belongs to another book"
- A TheTVDB answer of an unexpected shape (a list for the record, text for the status, an episode that isn't a record, a number past the column) is treated as missing data instead of failing the TV Time import's fallback
- A show matched through TheTVDB keeps its poster only when it comes from TheTVDB's artwork host and fits the stored key, so a poster that could never be served (or a long one that failed a TV Time import) is no longer stored
- A Renar import whose library row the database refuses on a constraint leaves that row out, counted as skipped, and goes on; before, the whole run failed with an internal error (TV Time's import already did this)
- A Renar import adds a new entry for a still-airing show marked completed to the completed-to-watching correction, as its existing entries get it
- A Renar import of a book whose Open Library work is gone and whose title is blank leaves the row out, counted; before, a second such book stopped the run
- Renar comment imports place replies in one pass, not one pass per level of nesting, so a long reply chain that arrives reversed no longer holds its import slot for hours (the TV Time import too)
- Locking a catalog title found after a concurrent insert of the same title happens as it does for a title found directly, so the title cleanup can't delete it before the request writes to it
- A Renar import that rolls back a library row's insert no longer leaves that title marked refreshed, so the next row naming it refreshes it again
- A TV Time import counts a film whose watch date can't be read as an error and also as the entry it wrote, so the film is counted and mapped for its comments
- Downloading an export answers 404 when the purge deletes the file after the check, instead of a server error
- A Renar import names the real cause when TMDB is down while it checks a streaming service: "TMDB could not be asked about" rather than "TMDB does not list"
- The diary no longer fails when an entry is deleted while it loads; the gone entry is left out
- Switching a like to a dislike (or back) whose reaction was removed at the same moment saves the new reaction instead of failing
- Editing a review that is deleted right after the edit answers 404 instead of a server error
- Rating one watch-through waits for any undo of the same title running at once, so the title's rating can't end up on a removed watch
- A reply whose parent comment was deleted while it was being posted answers 404 instead of a server error
- Relinking a library entry to a catalog title that was cleaned up at the same moment answers 404 instead of a server error
- Two undos of one film's or episode's rewatch sent together each remove one rewatch
- Home's Watch Next no longer fails when an entry changes or is deleted while the page loads
- A progress update that repeats the value already saved no longer moves the title up Home
- Removing a film's last watch, or moving a film back to want to watch, clears its finished date, so the diary no longer lists it
- A failed git-checkout update no longer resets away a commit or an edit made on the server while it ran: staging and the rollback both refuse, leaving the tree as it is, when HEAD moved or files outside the staged ones changed
- A Renar import stores a streaming service under the catalog's name, not the one written in the file, which used to rename that service for every account
- Deleting an app release whose file can't be removed (locked, no permission) still deletes the release and logs the file left behind, instead of failing after the row was gone
- A one-click update whose database upgrade fails now downgrades the schema to where it started before the old code comes back: an upgrade that adds a value to a database type commits the revisions before it, which the rollback used to leave in place under the old code
- A tarball update refuses a release that holds the server's own state (`.env`, `media/`, `logs/`, `certs/` and the like) instead of moving it aside; a git-checkout update checks again for uncommitted changes just before it starts, and verifies the very commit its check saw, not the tag as it is by then
- `backup-pull` no longer hangs on a server with many images: the list of images is sent while the copy already streams
- Unmarking an episode that wasn't marked keeps the progress typed in for a show with no marked episodes, instead of resetting it to 0
- Withdrawing an account's review rights a second time, or from an account never whitelisted, answers 409 and records nothing; it used to record a lasting decision and mail the user each time
- Banning an account and deleting it take the admin rows before the account row, the order every admin change uses, so two of them at once can't deadlock (the loser used to get a 500)
- A spent sign-in challenge is refused before its code is read, so a recovery code or authenticator code sent with it is no longer used up
- A reporter whose account was deleted while a decision's outcomes were being sent is skipped, and one failed outcome is logged and no longer stops the others from being sent
- `POST /admin/devices/challenge` answers `200 {"challenge": …}` for every device id, a random challenge that never verifies for an unknown or banned id, so it no longer tells paired phones apart from made-up ids; a new challenge no longer cancels the phone's earlier one (the newest five are kept), so unauthenticated requests can't keep a real phone from signing in
- Only a duplicate answers 409 when adding a library entry, writing a review or asking for an export; any other database refusal is logged and is a server error, not "already saved"
- The community rating of an episode numbered 0 (a pilot) can be read, as it can be written
- A Renar export made while subscribed no longer gives a lapsed account its premium theme, progress style, label style or colors; the free settings are imported
- The last admin who can sign in can't be banned (from the panel or `user-ban`), which would leave nobody to run the panel
- Pair a phone shows "Too many pairings are waiting" when every pending slot is taken, instead of a server error
- A finished show that a new episode brought back to "watching" stays "completed" when its owner marks it so again; the next check no longer overrules it
- A Renar export holding a file that isn't JSON is refused as damaged, instead of failing with a server error; Turnstile answering JSON that isn't an object fails the check instead of the request
- A ban whose database write fails for a reason other than a duplicate is raised and logged, no longer ignored
- An invite code's maximum uses above 2147483647 is refused with "max_uses must be at most 2147483647" instead of failing with a server error
- A Renar export whose profile, library or social file holds JSON of the wrong shape imports the rest, instead of failing as an internal error
- Titles with no TMDB entry (typed-in titles, books) are no longer queued for translation, so they no longer take the places of titles that have one
- A database refusal that isn't a duplicate is logged by its error code and constraint name only: Postgres' own message quotes the refused value, such as an e-mail, which no longer reaches the log
- An upload refused while it is read (too many files, or packed in a way that can't be read safely) answers 413 "This file is too large to import." or 422 "This file is damaged and can't be read." instead of "Unrecognized export file" or a server error
- A Renar export whose comment ids are lists, objects or true/false no longer fails the import: those comments are skipped and counted; dates without a time zone are UTC, and an unreadable one keeps the import time and is counted
- The rewatches one Renar import adds are capped for the whole import, as documented (they were capped per library entry), and every dropped one is counted
- A Renar export's library row with neither a title nor a usable id is skipped instead of creating an untitled title; importing again fills an existing book's empty page count and edition, and an entry that only gained episodes counts as updated
- A Renar import refreshes each title from TMDB once, not once per comment; a book's comments land on the book's title; an import whose account was deleted meanwhile stops with "This account no longer exists."
- Books in the library can be linked to their catalog match (every book answered "not a catalog match"); a relinked book gets an edition guess as an added book does
- A finished book's diary date no longer moves when its pages are edited, and a finished film marked finished again keeps its last-watched date
- Watch Next, the film history, list counts, editing a review and the new-episode check load in a fixed number of queries, not one per entry
- Setting up an authenticator in the admin panel counts wrong codes against the account's code budget, as every other code step does, and a wrong admin sign-in code counts against the account too
- Renaming an account in the admin panel refuses a name still on the released-name cooldown, as self-rename does
- A refunded code guess gives back the guess of its own request, never another one's
- Moderation tells and clears only the reporters its decision named: a report filed meanwhile on a comment, review or profile, or on a profile being banned, stays open
- Resending a username-change statement names the username the decision gave; resending one for a deleted account is refused cleanly
- A busy or crashed legal-notice send shows on the admin page; two admins saving the site settings at once no longer lose one save
- Exports load each watch's streaming service with the rest, not one query per watch
- `deploy-prod` stops with a clear message on a broken release preflight or an unreadable release archive; `renar-backend-sign` reads the version of its own checkout from any folder
- The update lock can't delete a fresh lock taken at the same moment; an unreadable worker marker and a skipped downgrade are logged
- A failed usage-count write is retried once at shutdown, and hits it still couldn't write are logged as lost
- Server commands no longer say "nothing was changed" when an earlier step of the action was already saved
- `backup-pull` stops at once when unpacking fails instead of waiting up to 30 minutes
- An image cleanup that times out on its lock no longer leaves a pooled database connection with a 5-second lock limit
- A TVDB caller with a valid token no longer waits behind a login; a malformed TVDB air date is logged; an expired streaming-service list is fetched once however many requests ask
- The daily adaptations refresh: an ordered Wikidata answer (a cut one is the same every run, and logged), a failing title due again a day later behind the others, also when Wikidata or Open Library is down, and a query waiting too long for a free connection fails as "Adaptations are unavailable right now"
- An episode still over the picture budget is refused before TMDB is asked
- Removing a comment as a moderator also records a decision for each reply it takes with it: each reply's author gets a statement of reasons and its reporters the outcome. Decisions keep each reporter's mail status (`moderation_decision_reporters`, migration `3c6a0e8f41b9`), so resending a statement also reaches the reporters whose e-mail failed
- A moderation measure is one transaction: its e-mails go out only once it is saved, and banning an account already banned is refused (409); a report filed while a comment or review is being removed waits for it and then answers 404
- A username and an e-mail address share one sign-in password budget per account
- An invite expiry at the very top of the date range is refused as invalid instead of failing; the authenticator set-up page no longer fails when its pending secret was cleared meanwhile
- Reporting, liking, disliking or blocking something deleted meanwhile answers 404; only a real duplicate counts as already done, and any other database refusal is logged and is a server error
- A season grade's duplicate is the only refusal treated as a concurrent save
- Adding a show as completed marks its aired episodes watched, as setting it completed later does; undoing a rewatch never removes the first watch (404 "No rewatch to undo" when there is no rewatch)
- `GET /media` and `GET /diary` take only the app's languages in `lang` (422 otherwise); `GET /comments` refuses a season without an episode and an episode scope on a film or book (422); the episode ratings of a title that isn't a show answer 422
- A film released today is listed under Upcoming; unmarking the last watched episode clears the show's last-watched date; a finished book stays fully read when its page count grows
- A relink that races an add of the same title answers 409
- Catalog: a title being added to a library can no longer be removed by the daily cleanup in the same moment; a malformed film catalog answer is a 502, not a server error; a book merge that collides keeps the stub and is logged; an Open Library or Wikidata answer over 8 MB is refused as unavailable; a Wikidata answer cut at its row limit no longer deletes the links past the cut; an adaptation refresh that never ran frees its place after 15 minutes; a picture of an unsupported size costs no fetch budget
- Imports: a damaged or deeply nested file is refused instead of failing; one import per account at a time, whatever its kind (409); a file too large is 413 on every path; a reader that can't start is 503; the status shows a running import before a finished one
- TV Time import: list and title names longer than their columns are cut to fit; a film whose watch can't be dated, a vanished entry or a lost race counts as a row error instead of stopping the import or a silent skip; a show file without its id column is refused as damaged; rewatches over the import limit are counted; ids from the file are checked before any lookup
- Renar import: only the JSON value true marks a favourite; a member of the wrong shape is counted as dropped; a block whose account is deleted meanwhile is dropped and counted
- Self-update: an unexpected error mid-update rolls back like a failed step; a full disk while downloading leaves no partial file; periodic tasks don't run while their settings can't be read
- A database error is logged by its code and first line only (the rest can quote row values); a constraint failure while caching a title's TVDB id or an image is logged and raised instead of ignored
- The README lists every route the app publishes in its API docs (lists, reviews, data export, e-mail confirmation, account-deletion cancel, `/media/keys`, one episode's rating, `/health`), and says that deleting an account starts the grace period instead of purging at once
- A premium user's own poster shows on a title's detail page (`GET /catalog/{id}`), as it already did in search and the local fallback
- A TheTVDB poster address longer than 255 characters is refused with a 422 on `POST /media` instead of being stored, where its picture could never be kept and broke for everyone; a stored one of that length is a 404
- A title deleted by the title cleanup while its TMDB details or season were being fetched is a 404 instead of a 500 (the cache write is locked for the title first, as the other writes are)
- Wikidata adaptation links to a title the cleanup deleted meanwhile are left out instead of failing the whole refresh with a 500; a title being refreshed (a book or a film or series) deleted meanwhile is a 404
- The daily adaptations refresh no longer stops at every run on one title with an unexpected error: that title is logged with its traceback and due again after a day, the others are refreshed, and the run is recorded as failed
- A book cover Open Library fails to answer (server error or outage) is a 404 that is asked again on the next view, instead of the book catalog's 502 answer
- A Renar import reads a date at the calendar's end with a zone (such as `0001-01-01T00:00:00+01:00`) as unreadable and carries on, instead of failing the whole import
- A TV Time import leaves out a movie runtime of hundreds of digits instead of failing the whole run
- An upload whose 7z reader can't start answers 503 "The import could not be started. Please try again shortly." and logs the failure, instead of a 500
- Database errors in the import job status, the usage counters and the export queue are logged as their SQLSTATE and the first line of the database's message, never with the row values Postgres quotes in its detail lines
- A title whose name grows when casefolded (such as "ß" to "ss") at 300 characters no longer fails a Renar or TV Time import: its key is cut to the column, and every lookup uses the same cut key
- A Renar import that meets a title the user adds through the app during the import fills the user's entry for it, instead of failing the run
- A TV Time import cuts a comment thread at the depth a thread shows, as the Renar import does, and counts the replies it leaves out
- A malformed answer from the film catalog, Open Library or Wikidata (a list where an object belongs, a number where text belongs) no longer ends in a 500: catalog details, seasons, search, trending and popular answer 502 "The film catalog is unavailable", and a stored title or episode skips just the field that is wrong
- `GET /import/status` says `finished` only once a new upload would be taken: an upload sent the moment an import ended no longer gets 409 "An import is already running"
- `GET /upcoming/history` reads a `before` cursor after today as today, so an episode or film not out yet never shows as history
- The git update check refuses a release whose signed files include a symbolic link, as it refuses any other unsigned file
- A moderator's request to an account route with a non-ASCII digit in the id ("²") no longer fails with a 500 in the role check
- The admin forms' "facts for the user" field is capped at 1000 characters on the server too (422 over it), as the form already shows
- A Turnstile development hostname must be a bare host name (no scheme, path or port); anything else is refused with a 422 when the settings are saved
- The self-update helper frees its lock even when its log file can't be opened, so the next update isn't blocked until the lock goes stale
- A TV Time import leaves out a malformed film-catalog search result, season or episode (wrong type, no id) instead of failing the row or the specials step
- A periodic task's row is written with one upsert: an admin toggle and the task's first run at the same moment no longer fail on the row's key
- The update check keeps only https addresses from a forge's release answer (a `javascript:` page link or a plain-http file is dropped), and reads a release's `.b3` and `.minisig` no further than their size caps

## [0.28.2] - 2026-12-09

### Fixed
- An authenticator code that is right but was already used (the one just typed to sign in, or a second sign-in within the same 30 seconds) is refused with "That code was just used" and costs nothing: no IP ban at the admin sign-in's code step, and no guess from the account's code budget there or in Pair a phone and New recovery codes; wrong codes are counted as before

## [0.28.1] - 2026-12-09

### Fixed
- A show you are caught up on leaves Home's in-progress list even when you never marked its earlier seasons, instead of offering to mark the next episode, which hasn't aired; only aired episodes after the last one you watched keep it there
- An image no longer used is removed from disk only after its database row is committed away, and a failure to remove it is logged as an error without failing the request that caused it
- The release signing key is created owner-only from the start, instead of readable by other users on the machine
- The release signing key's file takes its folder's permissions on Windows, where the owner-only mode can't be set: keep the key in a folder only its owner can read
- A production deploy checks its database dump before stopping the server, and keeps only the newest 10 dumps and code archives on the server
- An invite code's expiry entered with a time zone offset is stored as that instant, instead of being read as UTC and landing hours late
- Registration is refused with 503 when Turnstile is switched on and no secret key serves the host, instead of passing unchecked (a local dev setup, reached at localhost from the same machine, still registers without keys); the widget page answers 404 when Turnstile is off, and the callback refuses tokens longer than 2048 characters
- A failure after the server stop during a production deploy rolls back for any error, including command output that isn't UTF-8, instead of leaving prod stopped
- An import whose job fails to start no longer locks the user out of imports until the server restarts: the claim and the importer slot are given back, and the error is raised
- The prod backup pull retries and logs any failure, not only the expected kinds, and exits 1 instead of printing a traceback
- A custom poster or backdrop download uses the image connection pool, so a burst of image downloads no longer uses up the connections that search and details share with TMDB's JSON calls
- A database error other than the duplicate it was checked for is reported as an error when following a user or adding a user to the reviewer whitelist, instead of being logged as success
- A confirmation code is never written to the log: without a Brevo key the log says e-mail sending is not configured, instead of printing the code at DEBUG
- A rollback that has to undo an upgrade which can't be reversed (migrations 148493887b66, a3f8c1e97b52 and c4e8a1d07f52) now fails and names the revision, instead of reporting success with the new schema or data left in place
A production deploy whose rollback is refused by an upgrade with no way back gives the same by-hand steps as the INT32 refusal, and a self-update whose schema downgrade fails still puts the old files back before reporting the rollback as failed
- An X-Forwarded-For entry that isn't an IP address is no longer used as the client's address: the trusted proxy's own address is used instead
- An untrusted peer that sends X-Forwarded-For is logged once, naming the Cloudflare range list in users/proxy_networks.py as a possible cause when the peer is a Cloudflare edge
- A profile's follower and following counts leave out banned accounts, and a banned account's rank no longer counts toward the total
- A banned account is hidden from search, the activity feed, follower and following lists, title-page comments and reviews, and its profile and library answer 410 "This account is suspended" with nothing else about it; unbanning brings all of it back
- Signing up, renaming or changing an e-mail address answers "already taken" only for a real duplicate name or address; any other database refusal is logged and reported as an error instead of being passed off as a taken name
- A rating saved at the same moment as its owner's ban is counted once and never left counted for a banned account
- A banned account's ratings and likes or dislikes leave the averages, counts and reaction totals until it is unbanned; a rating saved while the ban lands is still counted exactly once, and two library changes for one account at the same moment never deadlock
- A banned account can still request, check and download its own data export with the token it already holds; every other route still refuses it
- A TV Time import no longer loads every item of a list it is about to update, only the list row and its lock
- A TV Time import takes the same list lock as the app's add, so two writers can't both pass a list's cap
- Banned accounts are left out of search, follow lists, the activity feed, title-page comments and reviews through one subquery, so the cost doesn't grow with the number of bans
- A banned account is left out of your blocked-users list while it is banned, and comes back when it is unbanned
- Changing an e-mail address, an admin's account edit and adding a list item answer 409 only for a real duplicate; any other database error is logged and raised
- A list takes at most 2000 titles: adding one more answers 409 with that limit, instead of letting a list grow without bound; a TV Time import stops at the same limit and counts the rest as skipped
- An export file that the server can't remove is logged as an error for the operator to delete by hand, instead of failing a deletion whose account is already gone
- Deleting an account removes its data export only once the deletion is committed, so a deletion the database refuses keeps the export the user can download
- Creating an account from the command line reports a name as taken only for a duplicate username or e-mail; any other database error is logged as an error and raised
- When an import's worker can't start and recording that failure also fails, the failure is logged as an error and the answer stays 503, instead of a 500
- A slowed wrong sign-in password no longer holds a database connection while it waits, and at most 4 such waits run at once: past that, the wrong password is answered at once without the delay
- A sign-in attempt is counted before its password is checked, so a burst of simultaneous guesses from one address can no longer all be checked
- A right password signs in even after wrong guesses at the same name from other addresses have spent the account-wide budget: those wrong guesses are slowed instead of refused, while the admin code step and password changes still refuse
- An import whose worker thread cannot start is recorded as failed and answers 503, instead of blocking the user's next import until the server restarts
- An invite code pasted with spaces or a line break around it is accepted
- The admin sign-in's return address refuses percent-encoded `..` segments and `//`, so it never leaves the panel
- An account whose e-mail address was saved with capitals before July 2026 can sign in with it again: every stored address is lower-cased and trimmed, and the database now refuses any other form
- A follow sent while the other person blocks you can no longer slip past the block, and the activity feed leaves out anyone on the other side of a block
- Banned accounts no longer count in the watch-time ranking, neither ahead of you nor in the total
- Pairing a phone with a code made before the account lost its admin role, or was banned or closed, is refused instead of failing with a server error
- Aired, upcoming and release-date checks use the UTC date everywhere, so the day no longer turns at a different hour depending on the server's time zone
- A custom poster picked from TMDB is refused as soon as its download passes 6 MB, the same limit as an uploaded image, instead of being read whole first
- With `TRUST_PROXY_HEADERS` on, `X-Forwarded-For` is only believed from Cloudflare's published ranges or the local machine, so a client reaching the server directly can't fake its address to dodge the per-address limits
- Wrong admin passwords are counted per account as well as per address, so guessing one admin's password from many addresses runs into the same back-off
- Imports in progress can hold at most 400 MB of uploads between them; past that the server answers "busy, try again" instead of running out of memory
- Two confirmation-e-mail resends sent at the same moment can no longer both pass the hourly limit

## [0.28.0] - 2026-12-08

### Added
- The admin Users list and each account's page show an `admin` or `moderator` pill beside the username
- The recovery codes page has Copy all, Download .txt and Print, and "I saved them" waits for a ticked "I have saved them somewhere safe"

### Changed
- The admin Security, recovery codes, Phones and Legal notices pages share one layout: cards with a title bar and padding, numbered pairing steps, a recovery-code meter, a pairing QR countdown and per-language previews that fold
- The phone's JSON sign-in routes moved out of `routers/admin/devices.py` into `phone_auth.py`
- `uv run ruff check` enforces the clean-code limits (complexity, statements, branches, locals, nesting, returns) and `tests/test_code_limits.py` the rest (4 parameters, 40-line functions, 500-line files, a reason on every `noqa`); every function and file in `src/`, `tests/` and `alembic/` is within them or carries its reason
- The test suite runs in parallel with pytest-xdist (`-n 4`); with `-n auto` the full coverage run takes about 27 minutes instead of 80

### Fixed
- The admin sign-in asked for an authenticator code before the account had one, so a new admin couldn't reach the set-up page; it now takes two steps: username and password, then the code page for an account with an authenticator or the set-up page for one without (every admin must have one)
- The sign-in's code field refused recovery codes in the browser (it only let digits through); the code page takes either
- Reloading the admin sign-in page at the code step no longer drops the page the admin was going to
- Wrong admin sign-in codes are counted per account as well as per address, so someone with the password can't spread code guesses over many addresses; past the account limit the code page asks to wait
- Migration `c3a9f1d7e824` (media entries split into shared titles) failed on Postgres for a database stopped at the revision before it ("type mediatype already exists") and for any existing rows (text written into the enum column); both ways of it and of `a1f4e9c30b77` are now tested with rows

## [0.27.0] - 2026-12-06

### Added
- `uv run user-create <username> <email>` makes an account from the server shell, with the register form's rules but no human check, invite or emailed code; the password is typed twice, piped, or generated with `--generate-password`

## [0.26.0] - 2026-12-02

### Removed

- **Breaking:** the shared admin login in `.env` (`ADMIN_USERNAME`, `ADMIN_PASSWORD_HASH`, `ADMIN_TOTP_SECRET`) and the `admin-totp` and `admin-password` commands. Only accounts granted a role sign in; the server refuses to start while those lines remain. Updating from 0.25 (whose server runs without these lines, and which has no `admin-grant` yet): delete the lines from `.env`, install the release by hand with `uv run deploy-prod v0.26.0` (not the Update button), then grant your account with `uv run admin-grant <username> admin` on the server and sign in to set up its authenticator

### Added

- Watches record where their date comes from
- Episode runtimes are stored
- App releases keep and serve their signature
- Titles store their countries, language, studios and networks
- Titles store their main cast, directors and creators
- A watch can say where it was watched
- The date of a watch can be set and corrected
- Every status change of a title is recorded with its date
- Admin and moderator roles on accounts (`uv run admin-grant`, `admin-revoke`, `admin-list`); the admin panel accepts these accounts, each setting up its own authenticator at its first sign-in (`uv run admin-reset-totp` clears a lost one), with one-time recovery codes shown at the set-up and replaceable from the new Security page. Moderators can open only the moderation and user pages. Set the new `ADMIN_KEY_FILE` only after updating, since older releases refuse unknown `.env` keys
- The one-click update installs only releases signed with the project's release key; each release attaches a `.minisig`, made with the new `uv run renar-backend-sign`
- Users are told in the app and by e-mail when the legal texts change (admin panel: Legal notices)
- Pair a phone with an admin account from the new Phones page: the phone signs in with its own key, each phone can be removed alone, and a new phone shows on the dashboard for a week

### Changed

- Activity stats leave out watches marked in bulk
- Watch time counts each episode's own runtime when TMDB or TheTVDB gives one, not the show's
- `GET /media` returns at most 60 entries per request to free accounts and 240 to premium ones
- Named the license version (PayBack License v2.0) in the README and the contributing guide
- Updated the libraries the server is built on (bcrypt 5.1, httpx 0.29, uvicorn 0.55, pyotp 2.12.2)

### Fixed

- Imports keep film dates and rewatches
- Unmarking or grading an episode no longer moves its show to the top of Home
- Stats count streaks and days by the local time of each watch
- A renewed certificate was not picked up until the next restart
- Test runs remove the database schemas and temporary folders that killed runs left behind
- The self-update no longer rolls back when the server misses the first reload request; it asks again every 10 seconds

## [0.25.0] - 2026-11-28

### Added

- The data export also holds your lists, reviews and activity, with dates,
  images and titles written the same way in every file
- Duplicate titles created during a TMDB or TheTVDB outage are merged into
  one, with their library entries, watches, ratings, comments, reviews and
  list items
- "Dismiss reports" on a reported profile, recorded as a moderation decision
  that tells the reporters no rule was broken
- The admin panel has a light look that follows the browser, and its Users and
  Invite Codes tables sort by column and refresh in place

### Changed

- Every request body has a size limit, checked before it is read
- Login, the e-mail confirmation endpoints and the web account deletion share
  one sign-in budget per account, whether it is typed as a username or an
  address; an account out of budget answers like a wrong password
- Every way to have a confirmation code mailed shares one budget per account
- Confirmation codes are logged only at `LOG_LEVEL=DEBUG`, and log lines name
  account ids instead of addresses
- Lifting a ban in the admin panel also clears the IP's strikes
- A request another site's page makes to a trap path no longer bans the
  visitor
- `backup-pull` ends a call to the VPS that hangs (5 minutes, 30 for a dump)
  and tries a failed pull once more a minute later
- A 7z import is read in a separate process with a memory and time limit,
  one at a time

### Fixed

- Specials could complete a show that still had regular episodes left
- Pointing a library entry at another title, or merging two titles, left the
  stored ratings and watch minutes on the old title
- Two quick episode changes on one entry could record a watch twice or
  miscount
- An e-mail change in progress marked the account as unconfirmed
- A shared poster could be loaded from any address a client sent
- `backup-pull` hung until the scheduled task was killed, so the dumps of
  2026-11-24 and 2026-11-25 were not copied

### Security

- An uploaded image or import file could take gigabytes of memory or hours to
  open: images are checked from their header, archives are checked before
  unpacking, and only the files and columns an import reads are kept
- Database work in the abuse guard no longer blocks the server while it runs

## [0.24.0] - 2026-11-23

### Added

- Sign-up asks you to confirm you're 14 or older and accept the Terms and
  Privacy Policy: `POST /auth/register` refuses an account without
  `accepts_terms: true` (422) and stores when it was accepted
  (`users.terms_accepted_at`). App versions up to 0.24.1 can't create
  accounts any more; signing in still works
- Moderation decisions are recorded and the user gets an e-mail with the
  reasons: removing a comment or review, suspending or closing an account,
  changing a username or withdrawing review rights as a measure, and
  dismissing reports. Each needs a reason from the Terms; people who
  reported the content are told the outcome; the admin panel has a
  "Moderation Decisions" page with each e-mail's status and a "Send again"
  button, and comments and reviews get a "Dismiss reports" action. The
  e-mails are in the user's app language
- `uv run backup-pull` copies the production database dumps and images to
  this PC (scheduled daily); the server dumps the database nightly and
  keeps 14 days
- The Terms of Service and the privacy policy say who runs Renar (Breren)
  and are available in Spanish

### Changed

- Server logs are kept for 30 days: both log files roll over at midnight
  UTC instead of by size, and self-update logs older than 30 days are
  deleted
- Home's Watch Next list: what you watched last stays #1, then shows you've
  started that have a new episode (newest first), then the rest by when you
  last watched them. Shows you never started no longer count as having new
  episodes and come last

### Fixed

- The first requests on a new database no longer fail with a 500 when several
  arrive at once (they raced to create the site settings)
- New episodes of a show you were up to date with reach Home: TMDB often
  adds a season's episodes a few at a time, and between two of them the
  season counted as finished and was never fetched again. The new-episode
  check now also fetches the season of any episode it finds missing
- Imported shows had no last-watched date, so Home showed the same
  arbitrary list whatever you watched. Both imports now set it from the
  imported watch dates, and a migration fixes existing accounts
- Deleted released usernames once their cooldown ends (the account purge
  task now does it)

### Security

- Hid a library entry's notes and personal link from other users
  (`GET /users/{id}/media`)
- Removed leaked personal data (an e-mail address, a username, a user
  folder name and a LAN address) from the repository history and from the
  source archives of releases 0.20.0 to 0.23.0

## [0.23.0] - 2026-11-16

### Added

- Users can block each other: neither sees the other's comments, reviews
  or profile (`POST`/`DELETE /users/{id}/block`, `GET /users/blocked`).
  A block also ends the follows between the two, and the block list is
  part of the data export and is restored when that export is imported
- Reviews and profiles can be reported to the moderators, not just
  comments (`POST`/`DELETE /media/reviews/{id}/report` and
  `/users/{id}/report`); the admin panel has "Reported reviews" and
  "Reported users" pages
- The privacy policy is published at renar.app/privacy. It now names the
  services that process data (Hetzner, Cloudflare and Turnstile, Brevo),
  says what is public, gives the 30-day deletion grace period, and covers
  storage in the EU under the GDPR
- `GET /diary`: the account's watch log, newest first, one dated row per
  watched episode or completed film, with paging and filters by type and
  date range; `utc_offset` makes the range follow the caller's local
  days, and `utc_offset_to` keeps it exact across a daylight-saving
  clock change
- Reviews can be liked and disliked (`POST`/`DELETE`
  `/media/reviews/{id}/like` and `/dislike`); review responses carry the
  counts and the caller's own reaction
- `GET /comments` takes `sort=asc|desc` to list threads oldest or newest
  first
- A season can be graded once every aired episode of it is watched
  (`PUT`/`DELETE` `/media/{id}/seasons/{season}/rating`); the grades are
  listed with the episodes and included in the `.renar` export and import
- `GET /media/episode-ratings/show`: the community average of every rated
  episode of a show in one call
- Serve the renar logo as `/favicon.ico` on every page, and show it on the
  admin sign-in page

### Changed

- The admin password is stored as an Argon2id hash (`ADMIN_PASSWORD_HASH`,
  made with `uv run admin-password`); a plain `ADMIN_PASSWORD` stops the
  server at boot
- The Terms of Service are written for publication: Spanish law, EU
  consumer protections, Hetzner as host, and the EU Digital Services Act
  for takedown notices
- Every dependency is up to date, including FastAPI 0.163, SQLAlchemy
  2.1, Pydantic 2.14, Starlette 1.10 and Alembic 1.20; no code change
  was needed
- Console log lines are shorter and aligned (time, level, short logger
  name, message), with colour on a terminal; the log files are unchanged
- `GET /stats`, `/stats/ranking`, `/stats/ranking/metrics`,
  `/premium/palette`, `/` and `/health` now describe their response in the
  OpenAPI schema, like every other JSON endpoint; a new test fails any
  future JSON endpoint that doesn't
- A full test run with coverage (`uv run pytest -m "not security" --cov`)
  also measures the integration test server, and fails below the coverage
  floor of 100% branch coverage set in `pyproject.toml`

### Security

- When Cloudflare Access is configured (`CF_ACCESS_TEAM_DOMAIN`,
  `CF_ACCESS_AUD`), admin routes require its signed header; requests that
  bypass Access get a 404
- Settings validation errors no longer print the offending value

### Fixed

- `alembic upgrade head` works on an empty database again: three old
  migrations imported today's trigger SQL, which names a column added
  later. Each now carries its own copy, and a new test replays the whole
  history and compares the result with the models
- `alembic check` no longer reports differences on `users` and
  `review_whitelist`: the models now describe the indexes the migrations
  built
- Browsers fetching the favicon no longer count as scanner probes
- A show added moments ago can have a complete season: its episode list is
  now synced when a season's completion is first checked, not only by the
  Upcoming feed and the notifier. Specials and season numbers TMDB doesn't
  list never start that sync
- The API surface snapshot test lists every router's endpoints again; since
  FastAPI 0.139 it only saw the three routes declared on the app itself
- Finished imports no longer stay in the server's memory until it
  restarts; their progress is dropped 10 minutes after they end
- The integration test server now exits cleanly when stopped with
  Ctrl+Break, so it always drops its throwaway Postgres schema instead of
  sometimes leaving it behind
- A `.renar` import no longer fails as a whole when one of the library
  entries it updates is deleted at the same moment; that entry is skipped
- The self-updater detaches its log file when it finishes, so a later run
  in the same process doesn't write to a closed file

## [0.22.1] - 2026-11-11

### Fixed

- The admin Server Update page shows the "Updated X → Y" (or "rolled back")
  banner once, instead of on every visit forever; failure banners that need
  attention still stay until a later update
- A bare `pytest` run no longer aborts at collection on certbot's
  unreadable `certs/` symlinks; tests are collected from `tests/` only

## [0.22.0] - 2026-11-10

### Added

- A Check now button on the admin Server Update page, and a Checked time
  showing when it last looked for a newer version

## [0.21.0] - 2026-11-10

### Added

- The admin panel's Server Update now also works on a server that isn't a
  git checkout (e.g. prod's tarball deploy): it installs the latest
  release's `renar_backend-<version>.tar.gz` after checking its `.b3`
  BLAKE3 sum, with the same rollback. New optional `.env` setting
  `UPDATE_RELEASE_URL` (GitHub's releases by default)

## [0.20.0] - 2026-11-10

### Added

- App-release hosting for in-app updates: `GET /app-releases/latest`, the
  APK download, the admin upload route, and an App Releases admin page (and
  dashboard tile) to list and delete uploaded builds.
- Admin panel: classic sign-in page with authenticator-app (TOTP) codes,
  session cookie and Log out button, replacing the HTTP Basic popup. Failed
  sign-ins count as abuse strikes (Exempt IPs skipped). New `.env` settings
  `ADMIN_TOTP_SECRET` (required for the panel) and `ADMIN_API_TOKEN` (for
  the APK upload script).
- One-click server update from the admin panel's new Server Update page:
  fast-forward to `origin/master`, sync dependencies, migrate and reload,
  with automatic rollback if anything fails.
- `uv run admin-totp` generates an authenticator secret with a terminal QR
  code; `uv run admin-unban <ip>` lifts every ban on an IP.

### Changed

- `GET /stats` reads only the watch timestamps it needs instead of whole
  watch rows, about 3–5× faster on that query for large libraries.

- A still-airing show you're up to date on now stays "watching" instead of
  being auto-completed. It becomes "completed" once the show ends, and goes
  back to "watching" if an ended show is revived. Setting an airing show
  to "completed" marks every aired episode watched and leaves it
  "watching". The same rule applies to TV Time and Renar imports, and a
  migration moves existing completed entries on airing shows back to
  "watching".

- The backlog moved from `docs/backlog.md` to `TODO.md`, with an index,
  a numbered item template, and a `[Blocking for 1.0]` or `[Future]` tag on
  every item. `CONTRIBUTING.md` links to it.

### Security

- Admin panel form posts now accept only the panel's own `Origin`, not the
  CORS allowlist, since its session is a cookie that every `*.renar.app`
  host shares a site with.
- Upgraded anyio, brotli, certifi, dnspython, filelock, msgpack, pillow,
  pyjwt, urllib3 and werkzeug past their published vulnerabilities

## [0.19.8] - 2026-09-30

### Fixed

- `GET /upcoming/history` could block for over a minute when it needed to
  backfill TV episode data for several newly-tracked shows in one request.
  The TMDB backfill (`sync_show_episodes`) now runs against a 3-second
  per-request budget; anything left over completes via a background task
  instead of blocking the response.
- `GET /tmdb/image/{size}/{filename}` now runs on its own isolated
  thread-pool limiter (40 slots) instead of the app-wide shared default —
  a burst of concurrent poster fetches (measured at 90+ in under a
  second) could previously starve unrelated endpoints (e.g.
  `GET /upcoming`) queued behind it on the same pool.

### Changed

- Raised the app-wide default thread-pool limiter from anyio's default of
  40 to 80 for additional headroom.

## [0.19.7] - 2026-09-23

### Fixed

- SQL wildcard injection via ILIKE: user-supplied search queries in
  `GET /media` (title/TMDB-cache search), `GET /tmdb/search` (local
  fallback), and `GET /social/users/search` were interpolated directly into
  `LIKE`/`ILIKE` patterns, letting a caller use `%` or `_` as SQL
  wildcards. An `escape_like()` helper now escapes `\`, `%`, and `_`
  before interpolation; all three call sites pass `escape="\\"` to
  SQLAlchemy so PostgreSQL interprets the escape prefix correctly. Unit
  tests for `escape_like` and an integration test covering literal `%`
  and `_` searches are added.

## [0.19.6] - 2026-09-07

### Fixed

- `image_proxy` now uses its own `httpx.Client` (`image_http_client`, 100
  max/30 keepalive connections) instead of sharing `http_client`'s
  20-connection pool with TMDB's JSON endpoints. A single Explore/home
  screen render can fire off dozens of poster/backdrop/still fetches at
  once; that burst alone could exhaust the shared pool, queuing requests
  past the limit until they hit the 15s timeout — surfacing as a poster
  that never loads until the view is rebuilt. Splitting the pool also stops
  an image burst from starving unrelated JSON calls (search/trending/
  details) that shared the same connections.

## [0.19.5] - 2026-09-07

### Added

- `response_model` coverage for the remaining 14 `media.py` endpoints
  (63/151 → 77/151), with new schemas `MediaKeyOut`, `TitleRatingOut`,
  `EpisodeStillOut`, `EpisodeListOut`, `RatingsSummaryOut`, `UndoRewatchOut`,
  and `WatchEventOut`.
- 22 new fuzz tests (38 → 60): binary-image fuzzing for the poster/backdrop/
  episode-still upload endpoints, plus a first fuzz pass over the admin
  sub-routers' `Form`/`Query` inputs, which had none of the `SafeStr`/
  `PG_INT32_MAX` guards the rest of the API already carried.
- `_itest/whitelist_reviewer/{username}` seeding endpoint in `_test_server.py`
  (mirrors `_set_premium`'s shortcut for the still-unbuilt payment
  processor), unlocking `POST /media/reviews` for renar-frontend's contract
  test.

### Fixed

- `CustomPosterSet` with an empty-string `image_b64` reached
  `fetch_poster_bytes(None)` and raised an unhandled `TypeError` — fixed
  with `min_length=1` on both source fields.
- A `tmdb_url` containing a control character raised `httpx.InvalidURL`,
  which isn't an `httpx.HTTPError` subclass and so escaped the existing
  `except` as an unhandled 500 — `CustomPosterSet` now rejects non-printable
  ASCII in the URL, and `fetch_poster_bytes` catches `InvalidURL` as a 422.
- `DELETE /media/{item_id}` crashed with a `ForeignKeyViolation` for any
  entry with a custom episode still — `LibraryEntry` had no relationship/
  cascade for `episode_custom_stills`. Added `cascade="all, delete-orphan"`
  plus an explicit `gc_image` pass so the still's image row doesn't leak.
- Granting premium with `days` large enough to overflow `datetime`'s range
  (including on top of an already-permanent grant) raised an unhandled
  error — now clamped by comparing against the remaining day count before
  constructing any `timedelta`.
- Any out-of-range integer, over-length string, or NUL byte reaching
  Postgres through a path/query/`Form` parameter (as opposed to a Pydantic
  request body, already guarded by `SafeStr`/`PG_INT32_MAX` since
  2026-09-03) escaped as an unhandled 500 across roughly 60 parameters on a
  dozen routers. Fixed with a single `DataError` exception handler in
  `main.py` translating it to a 422, rather than sixty per-parameter bounds
  — see `docs/design-decisions.md`.

## [0.19.4] - 2026-09-04

### Fixed

- `routers/admin/moderation.py`'s `list_comments()`: `like_counts`/
  `report_counts` ran an unscoped `GROUP BY` over the entire
  `comment_likes`/`comment_reports` tables on every admin page load instead
  of only the 500 comments actually rendered — now filtered to the shown
  comment IDs.
- `routers/media.py`'s `GET /media` and `GET /media/{id}/rewatch-events`,
  and `routers/social.py`'s `GET /users/{id}/following`/`followers`, accepted
  unbounded or negative `limit`/`offset` query params. Now validated via
  FastAPI `Query(ge=..., le=...)` (media: limit 1-2000; rewatch-events:
  limit 1-200, default 200; following/followers: limit 1-500) — out-of-range
  values now get a clean 422 instead of an unbounded read.

### Changed

- `pyproject.toml`'s `[tool.bandit]` gained `exclude_dirs = ["_devserver.py"]`
  (matched by bare filename — bandit compares against the raw, backslash-separated
  path on Windows, so a `src/.../_devserver.py`-style entry silently never
  matches there) to suppress B404/B603/B607 findings on that dev-only tool's
  hard-coded `subprocess` calls; inline `# nosec` doesn't suppress them due to
  a bandit nosec-parsing quirk for this pattern.
- `.gitignore`: added `.pytest_cache/`, `htmlcov/`, `dist/`, `*.egg-info/`.

## [0.19.3] - 2026-09-03

### Fixed

- `schemas.py`: fuzz-discovered production bug — any free-text field reaching
  Postgres with a NUL (`\x00`) byte crashed with an unhandled `psycopg.DataError`
  (500) because Pydantic's length validators accepted NUL as a valid character
  while Postgres text columns reject it. Fixed globally via a shared annotated
  type `SafeStr = Annotated[str, AfterValidator(_no_nul_bytes)]` that rejects NUL
  with a clean 422. Applied to all free-text write paths: `ListCreate.name`,
  `ListUpdate.name`, `CommentCreate.text`/`title`, `CommentReportCreate.reason`,
  `ReviewCreate.text`, `ReviewUpdate.text`, `LibraryEntryCreate.title`/`notes`/`url`,
  `LibraryEntryUpdate.notes`/`url`, `ListItemCreate.title`,
  `ProfileUpdate.username`, and `UserCreate.username` (refactored from per-field
  `field_validator` to the shared type). Added six deterministic regression tests
  in `tests/test_fuzz.py`.
- `users/security.py`'s `permaban()`: a failed DB persist was only logged, not
  re-raised, so a caller had no way to know the ban didn't actually stick beyond
  the in-memory guard. Now re-raises after logging.
- `routers/media.py`'s `PATCH /media/{id}`: an explicit `null` on `status`,
  `is_favorite`, or `episodes_watched` reached `setattr(item, field, None)`
  on a NOT NULL column — fuzz-discovered. Those fields are `Optional` only to
  support partial-update omission, never meant to accept a real `null`; added
  a field validator rejecting it on all three.
- `schemas.py`'s `RewatchCreate.season`/`episode` and `EpisodeBulk`'s episode
  list had no upper bound, so a value like `2**31` passed `ge=0` and then
  overflowed Postgres's `INTEGER` column — fuzz-discovered. Fixed with a
  shared `PG_INT32_MAX` bound. Found alongside it: a duplicate episode number
  in one `EpisodeBulk` request (`episodes: [0, 0]`) hit the unique-constraint
  check because `existing` was snapshotted once before the loop — fixed by
  deduping the incoming list first (`routers/media.py`'s `bulk_episodes`).

### Changed

- `response_model` coverage grown from 26/149 to 63/149 endpoints across
  `comments.py`, `export.py`, `imports.py`, `lists.py`, `media.py`,
  `notifications.py`, `reviews.py`, `social.py`, `svc.py`, `tmdb.py`, and
  `upcoming.py`, backed by ~25 new response schemas in `schemas.py`
  (`ListOut`/`ListDetailOut`, `TmdbResultOut` and friends, `ReviewOut`,
  `CommentOut`, `NotificationOut`, `ImportStatusOut`, `ExportStatusOut`,
  `UpcomingItemOut`, `BansOut`, `SvcStatusOut`, etc.) — no behaviour change,
  documents real response shapes for OpenAPI consumers and the frontend's
  contract test.

## [0.19.2] - 2026-09-02

### Fixed

- `users/renar_import.py`, `users/tvtime_import.py`, `routers/imports.py`:
  fixed check-then-act race where two concurrent `POST /import` requests for
  the same user could both pass the in-memory `is_running` check (before either
  called `start_job`) and launch duplicate background import threads. Added
  `_user_lock`/`_active_users` to each importer and a `try_start_job` function
  that atomically claims the per-user running slot; updated `_run`'s `finally`
  block to call `finish_user` so the slot is released when the import completes.
  Added three regression tests in `tests/test_imports.py`.
- `models.py`: declared `User.__table_args__` with explicit two-column
  `Index("ix_users_total_watch_minutes", "total_watch_minutes", "created_at")`
  to match the DB index migration `a7c2e9f4b816` intentionally created for
  ranking queries; previously the column-level `index=True` would cause
  `alembic check` to report drift and, if acted on, would silently drop the
  second column and degrade ranking-query performance.
- `models.py`: declared `ReviewWhitelist.__table_args__` with the named
  `UniqueConstraint("user_id", name="uq_review_whitelist_user_id")` matching
  what migration `88137cd72bc2` created in the DB; previously the column-level
  `unique=True` generated an unnamed constraint, causing `alembic check` drift.
- `tests/test_notifier_loops.py`: replaced bare `try/except CancelledError:
  pass` with `contextlib.suppress(asyncio.CancelledError)` (ruff SIM105).
- `tests/test_title_merge.py`: removed duplicate `#!/usr/bin/env python3`
  shebang and docstring block that caused E265/E402 ruff violations.
- `routers/media.py` (`list_episodes` endpoint): added
  `joinedload(EpisodeCustomStill.still_image)` to the custom-stills query so
  each `s.still_image.hash/source_url` access does not fire a separate
  `SELECT images` query (N+1 per custom still for premium users).
- `routers/reviews.py` (`list_reviews` endpoint): added
  `selectinload(Review.author)` to the reviews query so
  `review.author.username/avatar` accesses resolve in one batch query
  instead of one `SELECT users` query per review (N+1 per reviewer).
- `tests/test_tvdb_http.py`: applied ruff auto-format (trailing whitespace).
- `models.py` (`User.avatar_image`): set `lazy="joined"` on the relationship
  so every `User.avatar` access (comment threads, review lists, follower/
  following pages, profile search) resolves `avatar_image.hash` in the same
  query that loaded the User row, rather than issuing a separate
  `SELECT images` per distinct author (N+1 per author in any list endpoint
  that renders avatars — up to 100+ queries for a loaded comment thread).
- `users/usage.py` (`_record`, `_record_request_day`): replaced the
  check-then-act UPDATE-or-INSERT pattern with PostgreSQL
  `INSERT … ON CONFLICT DO UPDATE` upserts for authenticated-user counters
  (`endpoint_stats` and `request_days`).  The old pattern had a window where
  concurrent requests from the same user to the same endpoint all saw zero
  rows from the UPDATE and then all attempted INSERT, producing a
  UniqueViolation on `uq_endpoint_stat`/`uq_request_day` that silently
  discarded analytics events.  Under the 10-thread concurrency test this
  reliably logged an `IntegrityError` per losing thread even though the
  middleware's outer `except` prevented any 5xx response.  The upsert is
  atomic at the Postgres level and can never race.
- `users/security.py` (`permaban`): replaced the SELECT-then-INSERT guard
  (`if not db.query(BannedIP)…first(): db.add(…)`) with a savepoint-wrapped
  INSERT that catches `IntegrityError` and silently discards it.  The old
  pattern logged a spurious exception-level error whenever two concurrent
  requests from the same IP both triggered a permaban (honeypot, repeated
  strikes) before either had added the IP to `_permabanned`; the in-memory
  ban was already set so there was no functional impact, but the error log
  was misleading.
- `users/security.py` (`strike_and_maybe_ban`): added `with_for_update()` to
  the `Strike` row query and wrapped the initial INSERT in a savepoint with
  `IntegrityError` recovery.  The old read-modify-write was non-atomic: two
  concurrent ban triggers for the same offending IP (typical under a flood)
  both read the same `count`, both wrote `count + 1`, and the correct
  `count + 2` was never stored — systematically under-counting strikes and
  delaying permaban escalation under attack load.
- `routers/auth.py` (POST `/auth/register`): wrapped `db.commit()` in
  `try/except IntegrityError` so two simultaneous registrations with the same
  username/email that both pass the pre-commit SELECT check return 409 instead
  of propagating an unhandled `IntegrityError` as a 500.
- `routers/social.py` (POST `/users/{user_id}/follow`): wrapped `db.commit()`
  in `try/except IntegrityError` so a concurrent duplicate follow request
  silently becomes a no-op (204) rather than a 500 from `uq_follow_pair`.
- `routers/comments.py` (`_set_reaction`, `report_comment`): wrapped
  `db.commit()` in `try/except IntegrityError` on the `CommentLike` and
  `CommentReport` insert paths so concurrent duplicate reactions/reports from
  the same user are silently dropped rather than surfaced as 500.
- `routers/reviews.py` (POST create review): wrapped `db.commit()` in
  `try/except IntegrityError` so a concurrent duplicate submission from the
  same reviewer returns 409 instead of a 500.
- `tvdb/tvdb_store.py` (`sync_tvdb_episodes`): wrapped the `Episode` INSERT in
  a `begin_nested()` savepoint with `IntegrityError` catch so two concurrent
  TVDB syncs for the same show (e.g. triggered by simultaneous import jobs)
  do not crash on `uq_episode_key`; the losing thread now logs a debug message
  and continues.
- `routers/admin/users.py` (POST `/users/{user_id}/whitelist-review`): wrapped
  `db.commit()` in `try/except IntegrityError` so a double-submit of the
  whitelist form becomes a silent no-op rather than a 500.
- `routers/media.py` (POST create library entry): wrapped `db.commit()` in
  `try/except IntegrityError` so two simultaneous adds of the same title by
  the same user (e.g. double-tap on a slow connection) return 409 instead of
  propagating an unhandled `IntegrityError` as a 500.
- `routers/lists.py` (POST add list item): wrapped `db.commit()` in
  `try/except IntegrityError` so a concurrent duplicate-add race that bypasses
  the Python-level existence check returns 409 (matching the sequential-path
  response) instead of propagating the `uq_list_item` constraint violation as
  a 500; added a corresponding regression test to `tests/test_lists.py`.

## [0.19.1] - 2026-08-27

### Testing

- `tvdb_http.py`: 35% → 100% branch coverage (login cache, force-bypass,
  missing API key, request failures; `tvdb_get` not-configured, login-fails,
  401-relogin retry/failure, request exceptions).
- `social/notifier.py`: 53% → 86% branch coverage — all 8 periodic-task
  loops' enabled/disabled/success/failure branches, via a shared
  parametrized harness that deterministically stops each loop after one
  iteration.

### Removed

- Backlog: dropped the Cloudflare Turnstile entry — confirmed shipped, with
  nothing left to do.

## [0.19.0] - 2026-08-27

### Added

- Multi-session data sync: `library_changed`/`comment_changed`/
  `notification_changed` events now fan out over the existing `/events` SSE
  stream (`events.publish`) from every library-mutating endpoint
  (`routers/media.py`), comment create/delete/like/dislike
  (`routers/comments.py`), and new-episode notifications
  (`social/notifier.py`) — a second open session now picks up watch-status,
  library, comment, and notification changes without waiting on its own
  next navigation. See renar-frontend's matching `main.py` dispatch.
- Web-reachable account deletion: `GET`/`POST /auth/account-deletion`, a
  plain HTML form reusing the existing grace-period deletion
  (`accounts.request_deletion`) and the same throttled credential check
  `/confirm-email` already shares — satisfies Google Play's requirement that
  deletion be reachable without installing the app.
- `routers/admin/users.py`'s user-list page gained a "Bypassed Confirmation"
  stat tile (aggregate count of `User.email_confirmation_bypassed`).
- `docs/data-safety-audit.md`: field-by-field audit of every user-linked
  data table, reusable for both Google Play's Data Safety form and Apple's
  Privacy Nutrition Label.

### Fixed

- psycopg3's "cached plan must not change result type" error (stale
  prepared statements on pooled connections after an Alembic migration)
  now self-heals via a `DBAPIError` exception handler that disposes the
  connection pool and returns 503 for the one affected request, instead of
  requiring a manual app restart after every migration.

### Testing

- `pytest-cov` wired in for the first time (`[tool.coverage]` in
  `pyproject.toml`) — first real branch-coverage baseline: 82%.
- New fuzz coverage for `POST /comments`, `DELETE /comments/{id}`,
  `POST /notifications/{id}/read`, `DELETE /notifications/{id}`
  (`tests/test_fuzz.py`).

## [0.18.3] - 2026-08-26

### Fixed

- `GET /upcoming/history`: replaced the per-tracked-show `Episode` query loop
  with a single bulk query (`ROW_NUMBER() OVER (PARTITION BY title_id ...)`),
  closing the N+1 flagged in the backlog — a user tracking 50 shows no longer
  costs 50 separate episode round trips.

## [0.18.2] - 2026-08-26

### Fixed

- Background TMDB sync (episode check, film check, metadata resync): a
  `Title.tmdb_id` that 404s on TMDB (removed/merged upstream) is now cleared
  instead of logging the same dead-id warning on every run forever — clearing
  it lets `retry_unmatched_titles` pick the title back up and re-resolve it.
- Renar-export import: lock the target `LibraryEntry` row (`with_for_update`)
  and commit per row instead of once at the end, closing the same lost-update
  race as 0.18.1's TV Time import fix, now for the Renar-native import path.

## [0.18.1] - 2026-08-25

### Fixed

- TV Time import: lock the target `LibraryEntry` row (`with_for_update`) before
  reconciling, closing a race where two concurrent imports could interleave
  reads/writes on the same entry instead of serializing.

## [0.18.0] - 2026-08-25

### Added

- TV Time import: map `lists-prod-lists.csv` into `List`/`ListItem` rows;
  reconciles on re-import by `(user_id, name)`; dead-uuid and unresolvable
  items are counted in `list_items_skipped`, not errors.
- Per-rewatch rating history: `WatchEvent.rating`/`is_initial` (migration
  `a8f3c2e1d9b5`) make each watch-through's own rating a real row instead of
  only ever overwriting one value. `LibraryEntry.rating`/`EpisodeWatch.rating`
  stay as the denormalized latest-rating cache the existing aggregate
  triggers read — `_write_rating()` in `routers/media.py` is now the single
  write path keeping both in sync. New `PATCH /media/{item_id}/rewatch-events/{event_id}`
  edits or clears one specific watch-through's rating; `GET .../rewatch-events`
  now also returns each event's `rating`/`is_initial`. `POST .../rewatch` now
  rejects rewatching an episode/title that was never marked watched in the
  first place (422), instead of silently creating the first watch. See
  `docs/design-decisions.md`.
- Self-service account deletion now starts a `deletion_grace_days`-day grace
  period (default 30, admin-configurable) instead of purging immediately —
  `DELETE /auth/me` sets `User.deletion_requested_at`; `POST
  /auth/me/cancel-deletion` or simply logging back in during the window
  cancels it. New `account_purge` periodic task
  (`social/notifier.py`/`task_runs.py`) permanently removes accounts past
  their grace period. Admin panel: a "pending deletion" pill on the user
  detail page plus a cancel action.
- Anti username-squatter cooldown: a deleted account's username is recorded
  in the new `released_usernames` table and blocked from re-registration for
  `username_cooldown_days` days (default 30, admin-configurable) — closes
  the gap where a freed username could be immediately re-claimed.
- Custom lists: new `List`/`ListItem` tables (migration `88137cd72bc2`) and
  `routers/lists.py` — `GET/POST /lists`, `GET/PATCH/DELETE /lists/{id}`,
  add/remove/reorder items via `/lists/{id}/items`. A title is resolved the
  same way `POST /comments` does (tmdb_id-or-title, `find_or_create_title`).
- Reviews: new `Review`/`ReviewWhitelist` tables (same migration) and
  `routers/reviews.py` — longer write-ups distinct from Comments, gated to a
  hand-picked whitelist (`ReviewWhitelist`, admin-managed via
  `POST /admin/users/{id}/whitelist-review`/`unwhitelist-review`). One
  review per (user, title), text + a 1-100 rating. `UserOut.can_review`
  lets the frontend gate its composer without a separate round trip.
- `users/accounts.py`'s `delete_account` now also cleans up a deleted user's
  `List`/`Review`/`ReviewWhitelist` rows.
- Reviewer badge: `premium.flair()` and `UserOut` now carry `is_reviewer`
  (whitelist membership), alongside the existing premium/verified `badge` —
  every payload that already carries flair (comments, reviews, profile,
  activity feed) gets it too, batch-fetched per request
  (`reviews.reviewer_ids()`, one `IN (...)` query) rather than per author.
  See `docs/design-decisions.md`.
- Dev server (`_devserver.py`): when `ensure_port_free` finds the port
  already occupied and stdin is a real terminal, it now looks up the
  occupant PID and offers to kill it and retry, instead of only printing the
  manual `netstat`/`lsof` command to find it yourself — the occupant is
  almost always yesterday's orphaned reload worker.

## [0.17.0] - 2026-08-21

### Added

- HTTPS support in `__main__.py`: serves `certs/certbot-config/live/api.renar.app/{fullchain,privkey}.pem`
  via uvicorn's native `ssl_certfile`/`ssl_keyfile` when present (Let's
  Encrypt, DNS-01 via `certbot-dns-cloudflare` — see
  `docs/design-decisions.md`), falling back to plain HTTP when the cert
  files don't exist so local dev and a fresh checkout aren't blocked on one.
- `Title.release_date` exposed as `release_date` on `/tmdb` movie/show
  detail payloads (`routers/tmdb.py`'s `_map_details`), so the frontend can
  badge a not-yet-released title with its date.
- Dev/prod Cloudflare Turnstile key pairs, chosen per request from the
  incoming `Host` header against a new admin-panel-editable allowlist
  (`SiteSettings.turnstile_dev_hostnames`, Registration section — tag-input
  like Exempt IPs). `TURNSTILE_SITE_KEY`/`TURNSTILE_SECRET_KEY` renamed to
  `PROD_TURNSTILE_SITE_KEY`/`PROD_TURNSTILE_SECRET_KEY`; new
  `DEV_TURNSTILE_SITE_KEY`/`DEV_TURNSTILE_SECRET_KEY` for a second,
  `localhost`/dev-domain-scoped Cloudflare widget. Purely per-request and
  stateless — no client-sent flag, no global toggle to leave on by mistake
  (see `docs/design-decisions.md` for why the earlier `dev_mode` admin
  toggle broke a production APK build).
- `SecurityHeadersMiddleware`: the Turnstile widget page
  (`/auth/turnstile-widget/*`) now gets its own scoped CSP permitting
  Cloudflare's `challenges.cloudflare.com` script/iframe, instead of
  inheriting the strict `default-src 'none'` meant for JSON-only routes.

### Fixed

- Legal doc contact addresses and domain references (`docs/privacy-policy.md`,
  `docs/terms-of-service.md`, `docs/backlog.md`) updated from
  `renar.breren.com`/`*@renar.breren.com` to the now-registered `renar.app`
  domain.

## [0.16.0] - 2026-08-20

### Added

- `Title.release_date` exposed on `TitleOut` and `LibraryEntryOut` (via a new
  `LibraryEntry.release_date` passthrough), so a not-yet-released movie/show
  added to the library can show its release date — was already stored, just
  never returned to clients.
- `logs/renar-backend-errors.log`: a second rotating log file capturing only
  WARNING+ records (including unhandled-request-exception tracebacks), so a
  crash/error check doesn't mean scanning the full log's routine noise.

## [0.15.0] - 2026-08-20

### Fixed

- `list_media`'s `order_by=last_watched` (Home's Watch Next list):
  `_unwatched_aired_episode_clause()`'s nested `EXISTS` wasn't correlated to
  the outer `LibraryEntry` row, so SQLAlchemy silently cross-joined a fresh,
  uncorrelated `media_items` into that subquery instead of matching the
  specific item — turning "has *this* item's episode been watched" into
  "has *any* item's same season/episode number been watched by anyone".
  In a large library that matched almost everywhere, so nearly every
  in-progress show was wrongly treated as fully caught up and dropped from
  Home. Fixed with an explicit `.correlate(LibraryEntry, Episode)` on the
  inner `EXISTS`.

### Security

- `/svc/bans` and `/svc/strikes` (the internal-secret-guarded endpoints
  `renar_backend.routers.svc` exposes so the frontend's anti-abuse guard can
  share ban state) now track repeated wrong-secret attempts per IP and
  escalate through the same `strike_and_maybe_ban`/`permaban` path a probing
  scanner would hit. Previously these were exempt from
  `AbuseGuardMiddleware`'s probe-scanner ban entirely: the route is real (it
  always resolves and 404s by design, to hide whether the secret was just
  wrong or the route doesn't exist), so `_matches_no_route` never flagged it
  — a caller could hammer the secret indefinitely with no consequence short
  of the very high flood-ban threshold. Callers in `site_settings.exempt_ips`
  (127.0.0.1/::1 by default) are skipped entirely, so a misconfigured local
  deployment retrying with a stale secret can never end up banning the
  machine it's running on.

### Added

- `/tmdb/search`, `/tmdb/trending`, and `/tmdb/popular` now fall back to
  Renar's own catalog (substring title match / library-adds ranking) when
  TMDB itself is unreachable (502/503/504), instead of failing outright.
  A genuine "not found" (404) still surfaces as-is — only true TMDB
  outages trigger the fallback. Limited to titles already tracked by
  someone; discovering a title nobody's added yet still requires TMDB.
- `docs/terms-of-service.md`: draft Terms of Service, matching
  `docs/privacy-policy.md`'s DRAFT status and cross-linked with it.
  Covers eligibility/age, accounts, acceptable use, user content, a
  copyright/takedown contact path, TMDB attribution, premium, and
  liability — still needs `[EFFECTIVE DATE]`/`[HOSTING PROVIDER]`/
  `[JURISDICTION]`/`[GOVERNING LAW]` filled in and a legal review before
  publishing.

### Changed

- `docs/backlog.md`: replaced the stale "no privacy policy or ToS exist"
  item with an accurate "drafted but not published" one; added
  `[Blocking for 1.0]` items for the still-missing TMDB logo image (the
  required attribution text now ships in renar-frontend 0.17.4's new Legal
  screen, but not the logo) and for the missing DMCA/takedown process for
  user-submitted content; noted merchant-of-record/VAT/PCI scope on the
  existing premium-payments item.

## [0.14.0] - 2026-08-19

### Added

- `Title` now caches `imdb_id` and `wikidata_id`, synced from TMDB's
  `external_ids` alongside the existing details fetch (no extra API
  call) — groundwork for a future external ratings source (OMDb) and
  per-language Wikipedia links, tracked in `docs/backlog.md`.
- `Title.tvdb_id` is now also refreshed from that same TMDB payload on
  every details sync (previously only ever set via the TV Time import's
  TVDB fallback), collision-guarded against its unique index the same
  way `catalog/titles.py`'s `backfill_title_tvdb_id` already is.
- TheTVDB is now a genuine fallback *identity*, not just a name source for
  a retried TMDB search: when a show's TMDB match fails through every
  avenue (crosswalk, TVDB-name retry, plain title search) and
  `TVDB_API_KEY` is configured, the show is tracked under `Title.tvdb_id`
  with poster, overview, status, runtime, and episode list sourced
  directly from TheTVDB instead of sitting fully blank. TMDB always wins
  the moment it resolves — see `docs/design-decisions.md`.
- `PATCH /media/{id}` accepts an optional `tmdb_id` to manually relink an
  unmatched library entry (`_relink_tmdb` in `routers/media.py`) — the
  backend half of the frontend's "Link to catalog" dialog shipped in
  renar-frontend 0.17.0.
- `unmatched_title_retry`: a periodic background task (`task_runs.py` /
  `social/notifier.py`, every 6h by default) that re-attempts a TMDB match
  for every shared `Title` still unmatched, regardless of which user's
  import created it or whether they ever import again.
- `tmdb_get` now retries a 429/500/502/503/504 or network error up to 3
  attempts in place (honoring `Retry-After`, capped at 8s) before raising,
  instead of permanently degrading the row on a transient failure.
- Expanded test suite: new pytest markers (`integration`, `smoke`,
  `regression`, `contract`, `property`, `snapshot`, `security`, `load`,
  `mutation`, `fuzz`) covering real-process boot, property/fuzz-driven
  validation, snapshot regression, SAST + dependency scanning (bandit,
  pip-audit), and headless load testing (locust); see `README.md` for how
  to select each.

### Fixed

- TV Time import reconciliation now keys the "already in library" lookup
  on the raw source name instead of the TMDB-resolved title — a later
  re-import that resolves a match TMDB's title text differs from (language,
  punctuation, capitalization) was silently creating a duplicate
  `LibraryEntry` instead of healing the earlier unmatched row.

## [0.13.0] - 2026-08-18

### Added

- `GET /auth/me` now returns `grace_days_remaining` for unconfirmed
  accounts (`null` once confirmed), so the frontend can show the
  account's actual remaining grace period instead of a static default.

### Fixed

- `GET /media?status_filter=watching&order_by=last_watched` ("Watch
  Next"): a tv_show fully caught up on everything aired so far no
  longer lingers in the list — it now drops out until a new episode
  actually airs. Shows with no synced episode data, and films (which
  have no episode concept), are never affected by this rule.
- Same endpoint: a show with a genuinely new unwatched episode (aired
  after the show's own `last_watched_at`) now bubbles to position #2,
  right after whatever the user most recently actively watched, instead
  of sorting purely by last-watched time. An old backlog episode the
  user simply hasn't gotten to yet does not trigger this bump.

## [0.12.0] - 2026-08-17

### Added

- `GET/POST /comments` responses now include `seen_by_author` and
  `author_rating` per comment — the commenter's own watch state and 1-100
  grade for the thread's title/episode, resolved from their own library
  entry (`LibraryEntry.last_watched_at`/`.rating`) or, for an episode-
  scoped thread, their `EpisodeWatch` row for that exact episode
  (`comments.py`'s `_build_watch_info`, computed once per request off
  every commenter in the thread rather than per comment). Powers the
  frontend's comment share card, which shows a "seen" glyph and a small
  grade pill next to the commenter's name.

### Changed

- `/media/ratings`, `/media/ratings/batch` and `/media/episode-ratings`
  (the Renar community-average badges) now read from stored running
  totals — `titles.rating_sum`/`rating_count` and the new
  `episode_rating_aggregates` table — instead of recomputing the average
  over every individual rating on each call. Maintained incrementally by
  a Postgres trigger (`db_triggers.py`, migration `6eae4e5ba1c0`,
  backfilled from existing data) so a read is an O(1) indexed lookup
  regardless of how many people have rated a title, and the total can't
  drift since nothing can change a rating without the trigger running in
  the same transaction.

## [0.11.0] - 2026-08-11

### Added

- `POST /media/ratings/batch`: Renar average+count for up to 100 `tmdb_ids`
  at once (`RatingsBatchRequest`, one grouped `GROUP BY Title.tmdb_id`
  query), alongside the existing single-title `GET /media/ratings` —
  Explore's result grid needs one rating per card without a request per
  card.
- `GET /media/{id}/rewatch-events` / `DELETE /media/{id}/rewatch-events/{event_id}`:
  list (newest first) or remove one specific `WatchEvent` row, instead of
  only being able to undo the *latest* rewatch via the existing
  `POST/DELETE .../rewatch`. No schema change — these are new read/delete
  views onto rows that already existed.
- `User.countdown_colors` (migrations `e2c8a4f1d936`, `a4d8e1f39c62`): the
  Upcoming countdown pill's premium color override is now a JSONB map keyed
  by `COUNTDOWN_TIERS` (`"urgent"`, `"soon"`, `"later"`, `"past"` —
  `models.py`), replacing one flat color applied only to the two "urgent"
  tiers. `PremiumStyleUpdate.countdown_colors` takes the same per-key patch/
  merge semantics as `status_colors`; `routers/premium.py`'s `update_style`
  merges it the same way.
- `GET /tmdb/credits` now also returns a department-tagged `crew` list
  (every crew member other than the already-separate director(s)/
  creator(s), tagged with `department`/`job`), and the `cast` and
  `directors` lists are no longer capped (was 12 cast / 4 directors).
- `vote_count` now travels alongside `vote_average` in `/tmdb/search`,
  `/tmdb/trending`, `/tmdb/popular`, and title details.

### Changed

- **Rating scale: 1-10 → 1-100** (`schemas.py`'s `LibraryEntryCreate`/
  `LibraryEntryUpdate`/`EpisodeSet` bounds; `models.py` columns re-documented,
  no type change). Historical ratings migrated by ×10 (migration
  `b5f3a1c9d7e2`). TV Time star-rating imports rescale ×20 instead of ×2
  (`users/tvtime_import.py`). TMDB's `vote_average` rescales ×10 instead of
  rounding to one decimal (`routers/tmdb.py`). Displayed averages
  (`GET /media/ratings`, `/media/ratings/batch`, `_ratings_summary`,
  `GET /stats`'s `avg_rating`) now round to a plain integer instead of one
  decimal place. `GET /stats`'s `rating_distribution` is now bucketed into
  10 deciles (`"1-10"`, `"11-20"`, ..., `"91-100"`) instead of one bucket
  per raw value.
- Premium color fields (`ring_color`, `name_color`, `home_season_color`,
  `home_series_color`, `status_colors`, `countdown_colors`) now accept any
  well-formed `#rrggbb` hex (`schemas._HEX_COLOR_RE`) instead of requiring
  membership in `premium.PALETTE`. `GET /premium/palette` is unchanged —
  it's now a suggested-swatch list rather than an enforced allowlist.
- `routers/upcoming.py`'s `get_upcoming`/`get_upcoming_history`: each row's
  `poster_url` now comes from `entry.poster_url` (honors a premium user's
  custom poster override) instead of `title.poster_url`; all three queries
  now eager-load `WITH_TITLE_GENRES` to avoid a lazy load per row.
- `users/renar_import.py`: imported ratings are now clamped to `1-100` and
  discarded (not silently written) if they're outside that range or not a
  plain int — a corrupted/foreign-version export can no longer write an
  invalid rating via import.

### Fixed

- `routers/media.py`'s `_sync_progress`: the "completed no longer holds up"
  demotion branch now only runs when `total` (aired episode count) is
  truthy — previously a film (which has no episode concept, so `total` is
  always `None`) fell into this branch on every rewatch and was wrongly
  demoted from `completed` back to `want_to_watch`.

## [0.10.0] - 2026-08-03

### Added

- `users/premium.py`'s `THEME_NAMES` expanded: eight new built-in premium
  themes added (`solarized_dark`, `monokai`, `one_dark`, `everforest`,
  `everforest_light`, `catppuccin_latte`, `ayu_dark`, `ayu_light`);
  `gruvbox_soft` removed (the icon asset was dropped from the frontend in
  the same pass). Stored `theme` values that no longer appear in
  `THEME_NAMES` are not retroactively invalidated — only the next `PATCH
  /premium/style` that touches `theme` would fail a validation check.

### Fixed

- `__main__.py`'s uvicorn `run()` call now passes
  `timeout_graceful_shutdown=5`. Without it, a `Ctrl+C` while any `/events`
  (SSE) client was still connected caused uvicorn to log "Waiting for
  connections to close" and hang indefinitely — the SSE stream holds its
  HTTP connection open until the client disconnects, so uvicorn's default
  behavior was to wait for every frontend session to close before the
  process could exit. Five seconds is long enough for in-flight non-SSE
  requests to drain and short enough not to be noticeable in dev use.
  (The companion `_ShutdownCancellationSilencer` in `main.py`, shipped in
  0.9.0, addresses the traceback noise from torn-down connections; this
  addresses the hang that forced a second `Ctrl+C`.)

### Removed

- Three Alembic migrations ship in this release whose net schema effect is
  zero: `a1c9e4f7b3d2` (added `custom_themes` table, `users.custom_theme_id`
  FK, `site_settings.premium_custom_themes_enabled`), `aa0b78014ee0` (added
  `custom_themes.theme_colors`), and `02638e4154de` (drops all of the
  above). The custom-themes backend design was reverted before any release;
  the feature is handled frontend-only instead (see
  `docs/design-decisions.md` "Custom themes are frontend-only, not a backend
  resource"). Operators running `alembic upgrade head` will see all three
  execute in sequence; the resulting schema is identical to the pre-`a1c9e4f7b3d2`
  head.

## [0.9.0] - 2026-07-31

### Added

- `User.email_confirmation_bypassed` (migration `6d15f435ffcf`): marks
  accounts whose `email_confirmed` was set to `True` without a real OTP
  round trip — registered while `SiteSettings.email_confirmation_enabled`
  was off, or bulk-confirmed when an admin disabled that toggle. Purely
  informational (nothing re-gates on it); the admin user list's email
  tooltip now distinguishes "email confirmed" from "email confirmed
  (bypassed: OTP was off at signup or when disabled)".
- `/auth/confirm-email-session`, `/auth/resend-confirmation-session`,
  `/auth/change-unconfirmed-email-session`: bearer-token twins of the
  existing credential-based email-confirmation endpoints, for a
  still-logged-in but unconfirmed session (e.g. a restored session inside
  the grace period) where re-asking for the password would be redundant.
  `UserOut` gained `email_confirmation_bypassed` so the client can see it.
- Site Settings page grew an Email section: sender name/address,
  confirmation-code lifetime, login grace period, and unconfirmed-account
  cleanup age are now admin-editable (`SiteSettings.email_sender_address`/
  `email_sender_name`/`confirmation_code_ttl_minutes`, migration
  `4b2026dc80cd`; `email_confirmation_grace_days`/
  `unconfirmed_account_cleanup_days`, migration `68156a912acf`) instead of
  fixed constants in `users/email_confirmation.py`.

### Changed

- `routers/media.py`'s `_ratings_summary` now also returns the item's own
  `item_status`/`item_episodes_watched`/`item_current_season`/
  `item_current_episode` — fields a rating/watch toggle can silently
  auto-promote or demote (status changing on an episode toggle) — so a
  caller already holding the rating-summary response can update its own
  copy of the item without a follow-up `GET`. (Consumed by
  renar-frontend's `title_view.py`'s new `apply_item_status` helper.)
- `bulk_episodes`'s future-episode guard now runs one query for the whole
  batch (`_assert_no_future_episodes`) instead of one query per episode —
  up to ~24 queries for a full season down to 1.
- Admin user list/detail: premium and verified badges render as their
  actual brand SVG icon (matching the app) instead of a text pill; the
  "grandfathered" pill is gone (see the `email_confirmation_bypassed`
  entry above — the concept it named no longer exists); the email cell is
  now color-coded by confirmation state with a tooltip explaining why;
  granting the verified badge now asks for confirmation before submitting.

### Fixed

- Uvicorn logged a full "Exception in ASGI application" traceback for
  every open connection (notably the `/events` SSE stream) torn down by a
  Ctrl+C/shutdown — `asyncio.CancelledError`/`anyio.WouldBlock` are
  `BaseException` subclasses and skip every `except Exception` in the
  FastAPI/Starlette stack. `main.py`'s new `_ShutdownCancellationSilencer`
  wraps the app (served as `asgi_app`, kept separate from `app` so tests
  keep using the plain `FastAPI` instance) and downgrades it to one clean
  log line.
- `tmdb/tmdb_store.py`'s `warm_title_translations` held one DB session open
  for its entire loop of per-title TMDB HTTP round trips, starving the
  connection pool under load (incident 2026-07-29). Each title now gets
  its own short-lived session, released before the next title's network
  call.

## [0.8.0] - 2026-07-28

### Added

- `Image.source_url` (migration `40c05acfeddb`): the TMDB alternate URL an
  image was downloaded from, recorded by `image_row_for()` on whichever row
  the bytes resolve to, whenever that row doesn't have one yet — including
  a dedup hit against a row created before this column existed, or an
  upload-only row later matched by a TMDB pick with identical bytes
  (uploads themselves leave it `NULL`). The backfill-on-dedup-hit matters in
  practice: this column shipped with no backfill, so re-picking the exact
  alternate a user already had set — the obvious first thing to try — used
  to silently do nothing until this was added. `LibraryEntry` exposes the
  result as `custom_poster_source_url`/`custom_backdrop_source_url`, and
  `set_custom_poster`/`set_custom_backdrop`/`set_custom_episode_still`
  (`routers/media.py`) now pass `data.tmdb_url` through; `list_episodes`'
  `custom_stills[]` gained the equivalent `still_source_url`. Lets
  renar-frontend's alternates picker highlight whichever tile is the
  current pick — comparing the re-hosted `/images/<hash>` URL against TMDB
  CDN URLs could never match otherwise
- `InviteCode.last_used_at` (migration `a73fd0cecbb5`): set on every
  redemption (`routers/auth.py::register`). Used by the admin invites page
  to tell whether a code that's both past its `expires_at` and at its
  `max_uses` hit one boundary before the other, so the status pill (and
  which restore action to offer) reflects what actually happened first
- Admin invites page (`routers/admin/invites.py`): a code can now be both
  time-expired and use-exhausted at once — the row shows both status pills
  side by side instead of only one hiding the other. `POST
  /invites/{id}/reset-uses` resets an exhausted-only code's `uses` to 0;
  `POST /invites/{id}/restore-expiry` gives a time-expired code a new
  `expires_at` (or "Never") and resets `uses` together, via a per-row
  popover with the same 24h/7d/30d/Never/Custom chip presets as invite
  creation
- Admin settings page (`routers/admin/settings.py`): the exempt-IPs field
  is now a tag input (pill per IP + a bare text field in the same box)
  instead of a raw comma-separated text box, submitting the same
  comma-separated value the backend already parses
- `GET /events` (`routers/events.py`): Server-Sent Events stream pushing
  `settings_changed` to every open session of the caller's account,
  backed by an in-process pub/sub (`events.py`, single-worker only — see
  `docs/design-decisions.md`). `PATCH /auth/profile` and `PATCH
  /premium/style` (`routers/auth.py`, `routers/premium.py`) publish the
  event after committing, so a language/theme/style change on one device
  reaches every other open session without waiting on its next navigation
  or app-resume. SSE chosen over a WebSocket since the `websockets`
  package has no prebuilt wheels for renar-frontend's Android/iOS build
  targets — see renar-frontend's CHANGELOG for the client side
- `tests/test_events.py`: pub/sub unit coverage (subscribe/unsubscribe,
  publish delivery, publish to an unknown/empty user, publish dropping
  silently on a full queue) plus the `GET /events` auth gate; the stream's
  own infinite generator isn't opened directly since the sync `TestClient`
  can't hold it open and issue a second concurrent request without
  deadlocking against it

## [0.7.1] - 2026-07-28

### Added

- Export cooldown and expiry: `ExportJob.completed_at` (migration
  `275461ed120c`, backfilled to `queued_at` for existing ready rows), set
  when a build finishes (`export_queue.py::_run`). `POST /export/data`
  now 429s with a "you can request a new one in N days/hours" message
  (`routers/export.py::_format_retry_at`) while a ready export is still
  within its account's expiry window; `GET /export/data/status` and
  `/export/data/download` both fall back to `never_requested`/404 once
  that window passes, via the new shared `users/export.py::export_is_ready`
  (also closes a bug where a DB row could outlive its file and the two
  endpoints would disagree). Window is tier-based
  (`EXPORT_EXPIRY_DAYS_FREE` = 7, `EXPORT_EXPIRY_DAYS_PREMIUM` = 1 —
  same compute-priority-only reasoning as the existing queue-order perk)
- `users/export.py::purge_expired_exports()` deletes the file, `ExportJob`
  row, and `export_queue` in-memory cache entry for every expired ready
  export; run on a schedule by a new `export_cleanup` periodic task
  (`social/notifier.py::_export_cleanup_loop`, `task_runs.py`, admin
  Periodic Tasks page)
- `export_queue.forget()` — drops a user's cached progress entry, used by
  `purge_expired_exports` so a stale in-memory "ready" doesn't keep
  answering ready after the file and row are gone

### Fixed

- Marking future (unaired) episodes as watched was only blocked client-side;
  `PUT /media/{id}/episodes/{season}/{episode}` and
  `POST /media/{id}/episodes/bulk` accepted the same request straight against
  the API. Added `routers/media.py::_assert_not_future_episode()`, called
  before either endpoint writes an `EpisodeWatch` row, raising 422 when the
  episode exists in the `Episode` catalog with a known future `air_date`
  (missing catalog row or `NULL` air date is still allowed, treated as
  possibly aired/untracked). Six new tests in `tests/test_episodes.py`.

## [0.7.0] - 2026-07-27

### Added

- `users/renar_import.py`: restores an account from its own `users/export.py`
  `.7z` export (profile/library/comments/social) — the write side of GDPR
  Art. 20 data portability, so a lost account or a fresh install pointed at
  an empty database gets everything back. Every row already carries its
  own `tmdb_id` so there's no fuzzy TMDB matching; runs synchronously on one
  thread. Merge semantics mirror the TV Time importer: existing rows are
  only filled in or extended, never clobbered, so re-running is safe. Only
  `following` is restored on the social side
- `GET /import/sources`: lists `(kind, label)` for every registered
  importer, feeding the frontend's "which are you importing from?" picker
- `routers/imports.py` generalized from a single hardcoded TV Time importer
  to a registry (`IMPORTERS`) of pluggable origins, dispatched by
  auto-detecting the uploaded file's content rather than trusting the
  filename. `POST /import/tvtime` and `GET /import/tvtime/status` are
  replaced by `POST /import` (takes an optional `claimed_kind`, cross-checked
  against detection and rejected on mismatch) and `GET /import/status`
  (reports on whichever importer last ran for the caller)
- `ImportJob` (models.py) now keyed by `(user_id, kind)` instead of just
  `user_id` (migration `76058e1d65e8`, backfills existing rows to
  `kind='tvtime'`), so an account can hold outcomes from more than one
  import origin without one clobbering the other

### Changed

- `users/export.py`'s GDPR export is now a `.7z` archive with one JSON file
  per category (`profile.json`, `library.json`, `comments.json`,
  `social.json`) instead of a single `data.json` inside a `.zip` — mirrors
  how Google Takeout and similar exports split by category. Comment entries
  now also carry `id`, `parent_id`, `tmdb_id`, and `media_type` so
  `renar_import.py` can restitch reply chains and match titles without
  re-resolving them
- `GET /export/data/download` now names the file
  `renar-export-<built-at>.7z` (timestamp from the export's own build time,
  via `Content-Disposition`) instead of a fixed `renar-export.zip`

## [0.6.0] - 2026-07-26

### Added

- `library_entries.last_watched_at`: timestamp stamped only on genuine
  watch activity — an episode toggled watched/unwatched (`_sync_progress`),
  a rewatch (`POST`/`DELETE .../rewatch`), coarse progress edits
  (`episodes_watched`/`current_season`/`current_episode` via the `PATCH`),
  or a status change into `watching`/`completed`. Deliberately NOT touched
  by favorite, rating, notes, url, or any other `PATCH` field, so
  Home's "continue watching" ordering reflects real viewing history only.
  Migration `b7f3d0a91c4e` adds the column and backfills existing
  `watching`/`completed` rows from each item's latest `episode_watches.watched_at`
  (fallback: `updated_at`) so no in-progress show vanishes on rollout
- Composite index `ix_media_items_user_id_last_watched_at` (migration `b7f3d0a91c4e`)
- `users.password_changed_at`: bumped on every password change — self-service
  (`POST /auth/change_password`) and admin reset (`set_user_password`); migration
  `c1d4e7f2a9b6`. `users/auth.py`'s `get_current_user` rejects any bearer token
  whose `iat_ts` claim predates this value, so a leaked/stolen token stops working
  the instant the password it was minted under is replaced, rather than surviving
  for the rest of its expiry window. `iat_ts` is a custom float JWT claim carrying
  the issuance instant at full microsecond precision — the standard `iat` claim
  is floored to whole seconds by PyJWT, too coarse to distinguish tokens issued
  within the same second of a password change
- `POST /auth/change_password` now returns a `Token` (fresh access token) instead
  of 204 — since changing the password revokes every previously issued token
  (see above), the caller receives a new one automatically so their own session
  stays live without a separate login call
- `routers/media.py`'s `_mark_all_aired_watched`: called when `update_media` sets
  a show's `status` directly to `completed` without an accompanying
  `episodes_watched` count — fills in `EpisodeWatch` rows for every episode whose
  `air_date` is in the past, so per-episode ratings/rewatch have a real history
  to work from instead of zero rows; `_sync_progress` re-counts immediately after
  and won't demote the status (it uses the same aired-only threshold)
- `routers/media.py`'s `_aired_episode_total`: `_sync_progress` now uses the count
  of episodes with `air_date <= today` as the 100% threshold — a still-airing show
  the user has fully caught up on can now auto-promote to `completed` / "Caught up"
  instead of remaining stuck while future episodes are announced. Falls back to
  `Title.total_episodes` when no synced `Episode` rows exist for the title
- `_sync_progress` status demotion on unwatch: unwatching an episode can undo
  the `completed` auto-promotion, rolling back to `watching` (some episodes
  remain) or `want_to_watch` (no episodes remain); previously the status stayed
  `completed` forever once auto-promoted even if the user then unmarked episodes
- `DELETE /media/{item_id}/rewatch`: removes the most recent `WatchEvent` for
  a given item/episode, without touching the `EpisodeWatch` row — inverse of
  `POST .../rewatch`, one event at a time, so the user can step an
  already-rewatched episode down by one rather than jumping straight to
  fully-unwatched
- `list_media` (`GET /media`): new `order_by=last_watched` query parameter;
  orders by `library_entries.last_watched_at desc nullslast`. Default remains
  `updated_at desc`; Library browsing/filtering is unaffected. Used by Home's
  "continue watching" preview
- `create_media` (`POST /media`): stamps `last_watched_at` when an item is
  added directly in `watching` or `completed` status, matching `update_media`'s
  rule that a status transition into those states is itself a watch signal
- TV Time import: trailing-year extraction — TV Time appends a disambiguation
  year to same-named shows (`Shogun 1980`, `Shogun (1980)`); `_split_trailing_year`
  separates base title from year, passes `first_air_date_year` to TMDB, and
  retries without the year (then verbatim) on a miss
- TV Time import: CJK space-stripped retry — TMDB tokenizes on whitespace;
  a stray space in a CJK title that TV Time and TMDB space differently returns
  zero results; `_cjk_space_stripped` strips all spaces for a second query when
  the title contains CJK characters
- TV Time import: fuzzy fallback (`_fuzzy_search` / `_FUZZY_THRESHOLD = 0.8`) —
  drops trailing words from the query, collects a candidate pool across retries,
  picks the best `difflib.SequenceMatcher` match above the threshold; applied
  as the final fallback for both TV and movie matching after all exact/year-split
  retries fail
- TV Time import: one-off special/OVA fallback — items still unmatched after
  movie/show matching are tried as episode references: `_show_episode_splits`
  splits the name on `" - "` / `": "` into candidate show+episode pairs,
  `_search_tv` resolves the show, `_show_episode_pool` fetches every episode
  (season 0 included), and `_match_episode_in_pool` picks the best match above
  `_EPISODE_THRESHOLD = 0.75`; a missing show parent is created so the episode
  has somewhere to attach; `seen` tracks watched episodes across both the main
  loop and this fallback to avoid duplicates
- TV Time import: `_search_movie` falls back to `_search_tv` once the movie-side
  exhausts all retries — handles TV originals mis-catalogued as movies in TV
  Time exports; result is inserted as a `tv_show` entry using `name` /
  `first_air_date` fields rather than movie ones
- TV Time import: `_upsert_library_entry` now returns a fifth `duplicate_in_run`
  flag — the race loser in a concurrent same-run insert collision; callers skip
  the count for those entries so a brand-new account import never misreports a
  title as "already in your library"
- TV Time import: process-wide `_import_slots` semaphore (`MAX_CONCURRENT_IMPORTS
  = 3`) — concurrent imports over the cap get 429 instead of each holding up to
  200 MB simultaneously; slot acquired before reading the upload body, released
  in `_run_import`'s `finally` block
- `__main__.py`'s `_log_config()`: replaces the old `logging.basicConfig` + single
  filter with a full uvicorn-compatible log config — rotating file handler
  (`logs/renar-backend.log`, 10 MB × 5 backups, UTF-8, no ANSI codes), plain
  console handler; TMDB image proxy requests (`/tmdb/image/`) added to the
  console quiet-path filter while the file handler remains filter-free. `logs/`
  added to `.gitignore`
- `tests/test_admin.py`: email normalization test (admin edit must not create a
  case-variant duplicate), username normalization test
- `tests/test_auth.py`: `test_change_password_invalidates_previously_issued_token`,
  `test_activity_touch_throttled_within_interval`,
  `test_activity_touch_fires_again_after_interval`

- `routers/media.py`'s `update_media`: rejects `episodes_watched`,
  `current_season`, `current_episode` with 422 when the target item's
  `media_type` is `film` — those fields are TV-show-only and nothing
  previously stopped a buggy caller from writing them to a film row (the
  frontend hero-card bug did exactly this; see renar-frontend's changelog)

- `resync_tmdb_metadata` / `resync_tmdb_metadata_once` in
  `social/notifier.py`: periodic background job that re-fetches TMDB
  poster/backdrop/details for every tracked title regardless of watch
  status or show state — the only job that revisits completed/dropped/ended
  titles, so TMDB poster changes eventually reach them too
- `_tmdb_metadata_resync_loop` in `social/notifier.py`: fourth independent
  background loop, paused/rescheduled via the same `task_runs.py`
  enable/interval/status mechanism as the existing three; visible on the
  admin Periodic Tasks page
- `task_runs.py`: `TaskSpec` entry for `tmdb_metadata_resync` (label
  "TMDB metadata resync", group "General", default 2880-minute / 48-hour
  interval)
- `tests/test_tmdb_resync.py`: happy-path and error-path coverage for
  `resync_tmdb_metadata` (completed show, dropped film, fetch failure,
  empty library)
- `routers/tmdb.py`: `_poster_overrides` helper — for premium users,
  splices their `LibraryEntry.custom_poster_url` into `/tmdb/search`,
  `/tmdb/trending`, and `/tmdb/popular` results wherever the result set
  contains a title they have in their library
- `routers/tmdb.py`: `w1280` added to `ALLOWED_IMAGE_SIZES` for the
  frontend's tap-to-zoom backdrop dialog
- `alembic/versions/a3f8c1e97b52_remove_book_and_youtube_media_types.py`:
  migration that deletes `book`/`youtube` library entries and title rows,
  recreates the `mediatype` enum without those values, and drops the
  `author`/`page_count` columns from `titles`
- Cloudflare Turnstile captcha on registration: `users/turnstile.py`'s
  `verify_turnstile` calls Cloudflare's siteverify endpoint from
  `POST /auth/register`; `SiteSettings.turnstile_enabled` (migration
  `86c66fe120eb`) lets an admin fall back to IP rate-limiting only without
  touching `TURNSTILE_SITE_KEY`/`TURNSTILE_SECRET_KEY`. The widget itself is
  hosted backend-side (`new_widget_session`/`widget_html`/`set_widget_token`/
  `get_widget_token` in `users/turnstile.py`, `GET /auth/turnstile-widget/{id}`,
  `POST /auth/turnstile-callback/{id}`, `GET /auth/turnstile-token/{id}`)
  since Cloudflare's widget requires a real, Cloudflare-registered hostname
  and only the backend is reachable from both the web build and compiled
  mobile apps; session state is an in-process dict, so this needs moving to
  shared storage before running multiple uvicorn workers
- `GET /auth/registration-status`: now also returns `turnstile_site_key`
  (null when Turnstile isn't configured/enabled) and
  `email_confirmation_enabled`, both marked `Cache-Control: no-store` so an
  admin toggle takes effect on the very next app launch instead of whenever
  an intermediate cache's stale entry expires
- Registration/email-change confirmation codes: `users/email_confirmation.py`
  generates a 6-digit, bcrypt-hashed code (15-minute TTL, 8-attempt cap) and
  sends it via Brevo (`BREVO_API_KEY`/`EMAIL_SENDER_ADDRESS` in `.env`; unset
  key logs the would-be email instead of sending). New `routers/auth.py`
  endpoints: `POST /auth/confirm-email` (credential-based, not bearer-token,
  so an account past its login grace period can still confirm),
  `POST /auth/resend-confirmation` (throttled: 3 per 5 minutes per account),
  and `POST /auth/change-unconfirmed-email` (fixes a typo'd registration
  address pre-confirmation via a direct rewrite, skipping the two-step
  old-address-approves flow that already-confirmed accounts use). `register`
  sends a `"register"` code when `SiteSettings.email_confirmation_enabled` is
  on; `update_profile`'s email change now goes through a two-step
  `change_authorize`/`change_confirm` code pair instead of changing `email`
  immediately. `login` blocks an unconfirmed, non-grandfathered account once
  `EMAIL_CONFIRMATION_GRACE_DAYS` (7) have passed since `created_at`, with a
  distinct `email_not_confirmed` detail string so the frontend can route to
  a confirm screen instead of a dead end
- `models.py`: `User.email_confirmed` (indexed — filtered on every
  `/stats/ranking` request), `User.email_confirmation_grandfathered` (every
  account that existed before this feature shipped, backfilled by migration
  `ffffe2b24717` so an established user base isn't locked out on day one —
  see that migration's docstring for the exact bug it fixes in `ee151fb9d02c`'s
  original no-grandfathering design), `User.pending_email` (set while a
  two-step email change is awaiting confirmation); `SiteSettings.
  email_confirmation_enabled` (migration `4220e67045f7`); new
  `EmailConfirmationCode` model/table (migration `ee151fb9d02c`) storing
  `code_hash`, `purpose` (`register`/`change_authorize`/`change_confirm`),
  `attempts`, `expires_at`, `consumed_at`
- `db_triggers.py`: `app_counters.total_users` now counts only
  `email_confirmed` users, so a hand-registered throwaway account can't pad
  the `/stats/ranking` denominator or "ahead of me" count past a captcha
  alone — a second trigger (`trg_users_email_confirmed`) watches `UPDATE`s
  that flip the flag in either direction, since the email-change flow can
  flip a confirmed user back to unconfirmed until the new address verifies
- `task_runs.py`: `TaskSpec` entry for `email_confirmation_cleanup`
  (label "Email confirmation cleanup", group "Security", default
  360-minute interval); `social/notifier.py`'s
  `_email_confirmation_cleanup_loop` (fifth independent background loop)
  calls `users/email_confirmation.py`'s `cleanup_unconfirmed_accounts`,
  which deletes `email_confirmed=False`, non-grandfathered accounts older
  than 14 days via `users/accounts.py`'s `delete_account`, so a
  never-confirmed signup doesn't squat a username/email forever
- Personal-data export (GDPR Art. 20): `users/export.py`'s `build_export`
  reads every account, library, comment, and follow/follower row for a user
  directly off the ORM (deliberately not reusing the `*_out` API schemas, so
  the export stays complete and stable as the API surface evolves) into a
  zipped `data.json`. `users/export_queue.py` runs builds on a single
  background worker thread with a priority heap — premium requests dequeue
  ahead of free ones (compute-priority perk only; the export itself stays
  free for every account per GDPR Art. 20) — and mirrors live progress into
  the durable `ExportJob` row (migration `a4d6e1b8c2f7`) so a status poll
  after a server restart can tell "queued job got dropped" apart from
  "never requested". New `routers/export.py`: `POST /export/data` (queues a
  build, 409 if one is already in flight), `GET /export/data/status`,
  `GET /export/data/download`
- Admin **Premium Features** page (`routers/admin/premium.py`,
  `GET <ADMIN_PATH>/premium`): one card per premium perk (profile style,
  verification requests, background image, paid themes, paid progress
  styles, paid episode label styles, leaderboard ranking) grouped into
  Profile & identity / Appearance & personalization / Stats & competition
  sections, each with its own instant on/off switch
  (`POST <ADMIN_PATH>/premium/toggle`) backed by a new
  `SiteSettings.premium_<feature>_enabled` column per feature (migrations
  `b4c6a1e0f923` for style/verification/background/themes/progress_style/
  episode_label, `a1f5e8c3d629` for ranking); tile added to the admin
  dashboard. `users/premium.py`: `PremiumFeature` literal, `PREMIUM_FEATURES`,
  `feature_enabled()` (site-wide toggle lookup), `premium_active()`
  (subscription active AND that perk's toggle on) — `require_premium` in
  `users/auth.py` still only checks the subscription itself; each
  endpoint/field checks its own feature toggle separately since they
  disable one perk at a time rather than premium as a whole. Enforced in
  `routers/auth.py`'s `update_profile` (background image, themes, progress
  style, episode label style), `routers/premium.py`'s `update_style` and
  `request_verification`, and `routers/stats.py`'s ranking endpoints
- Paid episode label styles: `users/premium.py`'s `FREE_EPISODE_LABEL_STYLES`
  (`"cross"` only) / `EPISODE_LABEL_STYLES` (adds `standard`, `literal`,
  `verbose`); `User.episode_label_style` column (migration `c7d8e9f0a1b2`);
  `ProfileUpdate.episode_label_style` with a validator against
  `EPISODE_LABEL_STYLES`
- Premium per-status Library accent colors: `User.status_colors` JSONB column
  (migration `d3e9f6a2b7c1`); `PremiumStyleUpdate.status_colors` accepts a
  per-key patch (`{"status": "#hex" | None}` — `None` clears that one status,
  omitted keys keep their value, top-level `None` clears all), validated
  against `WatchStatus` members and `PALETTE`; `routers/premium.py`'s
  `update_style` merges the patch into the stored dict instead of replacing
  it wholesale
- Admin **Users** page: "Until date" and "Grant forever" premium-grant forms
  alongside the existing "Grant days" one (`routers/admin/users.py`'s
  `grant_premium` now accepts `days` OR `until_date` OR `forever`, dropping
  the old 3650-day cap on `days`); `PREMIUM_FOREVER` sentinel
  (`datetime(9999, 1, 1, tzinfo=UTC)`, since `is_premium` only ever checks
  `premium_until > utcnow()` and `datetime.max` doesn't round-trip through
  every DB driver); "email confirmed" / "grandfathered" pills next to a
  user's existing premium/verified pills
- TV Time import now also carries over comments and rewatch counts:
  `routers/imports.py` reads `show_comment.csv`/`episode_comment.csv`/
  `comments-prod-comments.csv` (filtered to `type` `comment`/`reply` rows)
  into `Comment` rows, reconstructing reply threads via each row's TV Time
  `id`/`parent_comment_id` (or `uuid`/`parent_uuid` for movie comments)
  through a retry-until-no-progress loop so a self-reply chain resolves
  regardless of row order — a reply whose parent is never one of this user's
  own comments (the common case: a reply to another TV Time user) is
  dropped rather than filed as a fake root comment. `rewatched_episode.csv`
  tops up each episode's `WatchEvent` row count to TV Time's own `cpt`
  count without ever double-counting a rewatch already logged manually or
  via `POST /rewatch`, and creates the `EpisodeWatch` row if missing.
  `_match_show` now falls back to a plain TMDB title search
  (`_search_tv(name)`) when both the TVDB-id lookup and the TVDB-alias
  retry come up empty (or no `TVDB_API_KEY` is set), instead of leaving the
  show unmatched
- `catalog/titles.py`'s `backfill_title_tmdb_id`: fills in `tmdb_id` (and
  any still-missing poster/runtime/episode-count metadata) on a `Title` that
  was created without a TMDB match on an earlier import run, called from
  `routers/imports.py`'s `_upsert_library_entry` whenever a later run
  resolves a `tmdb_id` for a title-text match that previously had none —
  without this, a text-matched reconcile updated the `LibraryEntry` but
  left the underlying `Title` permanently degraded. Race-safe: a concurrent
  worker claiming the same `tmdb_id` for a different `Title` (a genuine
  `uq_title_tmdb` collision) is caught and skipped rather than raised
- `import_jobs` table (migration `b2f7a6d391ea`) and new `ImportJob` model:
  durable marker for a user's last TV Time import outcome, written at job
  start and completion/failure only, so `GET /import/tvtime/status` can
  tell "server restarted mid-import" apart from "never run" after the
  in-memory `_progress` dict is lost; `routers/imports.py`'s `_run_import`
  now also tracks per-row `errors` (infra failures) separately from
  `skipped` (normal dedupe) in the returned summary
- `GET /upcoming` and `GET /upcoming/history` (`routers/upcoming.py`) both
  gained a `media_type` query filter and now return `tmdb_id` per entry

### Changed

- `routers/tmdb.py` `image_proxy`: no longer injects `db` via
  `Depends(get_db)` — each of the two short DB touches now opens its own
  `SessionLocal()` so a pooled connection is not held across the outbound
  TMDB fetch; grid loads of unseen posters are no longer bottlenecked by
  the DB pool size
- `routers/tmdb.py` `alternate_episode_stills`: episode still URLs changed
  from `w780` to `original` for full-resolution stills
- `routers/tmdb.py` `season_tmdb`: per-episode still URLs changed from
  `w342` to `w300`
- `tmdb/tmdb_http.py`: in-memory TMDB cache TTL raised from 30 minutes to
  6 hours (`CACHE_TTL_SECONDS`); trending/popular/search results don't
  meaningfully change within a day on TMDB's side
- `social/notifier.py` `check_new_episodes` / `check_upcoming_films`:
  changed from one batch commit per full scan to one `db.commit()` per
  title, to avoid holding `tmdb_cache` row locks across the entire loop and
  deadlocking against concurrent background loops updating the same rows in
  a different order
- `media/http_cache.py` module docstring: removed references to Open
  Library and YouTube Data API (no longer used)
- `UserCreate`/`register`: emails are now normalized (`.strip().lower()`)
  before the uniqueness check and storage, in `routers/auth.py`'s `register`
  and `update_profile`, so `Foo@Example.com` and `foo@example.com` can't
  both register or collide inconsistently
- `routers/admin/settings.py`: Site Settings page gained Turnstile captcha
  and Email confirmation status chips/toggles, plus warning banners when
  `TURNSTILE_SITE_KEY`/`TURNSTILE_SECRET_KEY` or `BREVO_API_KEY` aren't set
  in `.env`; turning email confirmation off bulk-confirms every currently
  unconfirmed account (one row-level `UPDATE`, so `app_counters.total_users`
  comes out correct via the existing trigger without a separate resync)
  instead of leaving them silently excluded from login/ranking forever
- `routers/upcoming.py`'s `get_upcoming_history`: TV and film history are now
  queried independently (each skipped entirely when `media_type` filters the
  other out) instead of always running both; the history cutoff moved from
  `today + 1 day` to `today`, so a title releasing/airing today shows only
  once, under `/upcoming`, instead of also appearing in `/upcoming/history`
- `__main__.py`: `uvicorn.access` logs for high-frequency polling endpoints
  (`/import/*/status`, `/auth/me`) are now filtered out via a
  `logging.Filter`, so they don't drown out real request traffic in server
  logs (console only; file handler below is now filter-free)
- `pyproject.toml`: added `fastapi.Form` to ruff's
  `flake8-bugbear.extend-immutable-calls` (the admin premium-toggle and
  settings forms use `Form(...)` defaults the same intended way as the
  existing `Depends`/`Query` entries)
- `users/auth.py`'s `_touch_activity`: throttled to at most one DB write per
  `_ACTIVITY_TOUCH_INTERVAL` (15 minutes) per user — all current readers of
  `last_active_at` (admin analytics `active_today`/`active_7d`, admin
  user-detail page, GDPR export) only need day-level accuracy; the previous
  per-request commit was the highest-frequency write on the app's busiest
  dependency
- `routers/admin/users.py`'s `edit_user`: email and username are now
  normalized (`.strip().lower()` / `.strip()`) before the uniqueness check,
  mirroring self-service `register`/`update_profile` — previously an admin
  edit could create a case-variant email duplicate that the unique index
  (case-sensitive) wouldn't catch
- `routers/admin/users.py`'s `set_user_password`: stamps
  `user.password_changed_at = utcnow()`, invalidating any tokens the
  target user currently holds — same effect as the self-service path
- `routers/admin/_html.py`: account-action cards are now laid out in a
  two-column `.actions-grid` (responsive: collapses to one column on
  narrow viewport widths)
- `routers/social.py`'s `list_following` / `list_followers`: apply
  `_DEFAULT_LIST_LIMIT = 60` when `limit` is omitted; previously returned
  an unbounded response regardless of how large the follower/following list was
- `users/export_queue.py`'s `_run`: export failure no longer exposes the
  raw exception string via `ExportJob.error` or `GET /export/data/status`
  — a generic user-facing message is stored instead; the real exception
  still reaches the server log. Same treatment applied to import failures
  in `routers/imports.py`'s `_run_import`
- `database.py`: `create_engine` now passes `connect_args={"connect_timeout": 5}`
  — caps new connection attempts at 5 seconds so a request fails fast with
  a clear error when the DB host is unreachable, instead of hanging until
  the OS TCP timeout fires

### Removed

- `routers/books.py` and `routers/youtube.py` — books and YouTube media
  type support dropped; endpoints, models, and imports removed
- `tests/test_books.py` and `tests/test_youtube.py`
- `models.py`: `MediaType.youtube` / `MediaType.book` enum values; `Title`
  columns `author` / `page_count`; `LibraryEntry` properties `author` /
  `page_count`
- `schemas.py`: `author` / `page_count` fields from `TitleOut`,
  `LibraryEntryCreate`, `LibraryEntryOut`
- `catalog/titles.py` `find_or_create_title`: `author` / `page_count`
  parameters
- `config.py` / `.env.example`: `YOUTUBE_API_KEY` / `youtube_api_key`
  setting (YouTube Data API v3 key no longer needed)
- `routers/stats.py`: `youtube_watched`, `books_read`, `pages_read`
  stat counters from `GET /stats` response

### Fixed

- TV Time import: shows resolved via the concurrent-insert-race path
  (same-run `duplicate_in_run`) were previously counted as "already in your
  library" even on a brand-new account — `duplicate_in_run` now correctly
  skips them in every counting branch so they neither inflate "already in
  library" nor double-count a title that one sibling worker already claimed

- `users/accounts.py`'s `delete_account`: `EpisodeCustomStill` rows have no
  ORM relationship on `LibraryEntry` and no DB-level `ON DELETE CASCADE`, so
  deleting a user whose library entries had custom episode stills previously
  left those rows (and their still images) orphaned instead of being cleaned
  up; now explicitly deleted (with their images GC'd) before the cascading
  user delete. Also now clears `EmailConfirmationCode`, `ExportJob`,
  `ImportJob` rows and the on-disk export zip for the deleted user, and
  nulls (rather than leaves dangling) `InviteCode.created_by_user_id` for
  codes the user created, since those codes may still be valid and in use
  by others

## [0.5.0] - 2026-07-18

### Added

- Admin panel: `trust_proxy_headers`/`exempt_ips` are now live-editable from
  `<ADMIN_PATH>/settings` (Network & exemptions section), backed by the
  `site_settings` DB row instead of requiring an `.env` edit + restart

### Changed

- Project renamed from Xoutaim to Renar: package `xoutaim_backend` →
  `renar_backend`, PyPI/project name `xoutaim-backend` → `renar-backend`,
  `INTERNAL_SERVICE_SECRET` counterpart env var on the frontend
  `XOUTAIM_INTERNAL_SECRET` → `RENAR_INTERNAL_SECRET`. Subdomain decided as
  `renar.breren.com` (see `docs/backlog.md`, Infrastructure section)

### Fixed

- Comments N+1: `routers/comments.py`'s `_comment_out` walked
  `Comment.author`/`.likes`/`.reports`/`.replies` per node, firing on the order
  of hundreds to thousands of queries for a page of nested comments. Added
  `social/comment_threads.load_thread()` (one recursive CTE + three
  `selectinload`s) so a whole thread loads in a fixed number of queries
  regardless of size/depth
- `routers/social.py`'s `activity_feed` wasn't eager-loading `title_ref`/
  genres/custom images, causing a lazy load per row (up to 50/request)
- Missing composite indexes on `Notification`: replaced the low-cardinality
  standalone `read` index with `(user_id, read)` and `(user_id, created_at)`
  (migration `45a9dba29ff9`), matching `LibraryEntry`'s existing pattern

## [0.4.0] - 2026-07-17

### Added

- Test coverage for `routers/books.py` (`tests/test_books.py`), matching the mocking
  approach already used for `routers/youtube.py`
- `periodic_task_runs` table (migration `f2a7c9d1b3e4`, extended by `a4e8d0c62f17`
  and `b7c3f5a91d02`): per-task `enabled` flag, `interval_minutes`, and last-run
  status (`ok` / `error` / `skipped`, started/finished timestamps, a free-text
  detail) — replaces the old grouped `site_settings` toggles with one independently
  controllable row per background task
- `task_runs.py`: registry of background tasks (`episode_check`,
  `episode_history_sync`, `film_check`, `strike_cleanup`), each with its own
  media-type `group` (TV Shows / Films / Security) for the admin UI; short-TTL
  cached `is_enabled()` / `get_interval_minutes()` reads (same pattern as
  `site_settings.current()`) and `set_enabled()` / `set_interval_minutes()` /
  `record_run()` writes
- Admin panel: **Periodic Tasks** tile and page (`GET <ADMIN_PATH>/periodic-tasks`),
  replacing the toggle-only section that used to live on Site Settings — cards
  grouped by media type, each task independently enabled/disabled
  (`POST .../periodic-tasks/toggle`) and rescheduled
  (`POST .../periodic-tasks/interval`), showing live status: last run, result
  detail, and an estimated next run

### Changed

- Consolidated `DEFAULT_FILM_RUNTIME` / `DEFAULT_EPISODE_RUNTIME`, previously duplicated
  in `db_triggers.py` and `routers/stats.py`, into a single `src/renar_backend/constants.py`
  source of truth; `routers/social.py` now imports from there directly instead of via
  `routers/stats.py`
- Admin Invite Codes page (`routers/admin/`): revoked status pill now uses a distinct
  color instead of gray, newly generated codes are copied to the clipboard automatically,
  and the invite table has a refresh button matching the Users page pattern
- Admin Invite Codes page: the "just generated" banner now auto-hides itself after 8s;
  the table has a search box + status chips (client-side filter) and sortable columns
  (click a header to sort, click again to reverse); a permanent **Delete** action
  (`POST <ADMIN_PATH>/invites/{id}/delete`) sits alongside the existing soft **Revoke**
  — nothing references `invite_codes.id` as a foreign key, so the delete is a plain
  hard delete with no cascade concerns
- Admin Invite Codes page: Revoke, Restore, and Delete are now visually distinct
  (`.btn-warn` amber / `.btn-good` green / `.btn-purge` red) instead of all three
  sharing the red "destructive" style; added a **Restore** action
  (`POST <ADMIN_PATH>/invites/{id}/restore`) that clears the `revoked` flag without
  otherwise touching the code (an already-expired code stays expired)
- `invite_codes.created_by_admin`: admin-panel-generated invites now record the
  HTTP Basic admin's username as plain text, since that auth is a single
  env-configured credential with no `users.id` row to point `created_by_user_id`
  at — the Created by column previously showed "—" for every admin-created code
  (`models.py`, `routers/admin/`, migration `23dd41789cea`)
- `notifier.run_periodic()` split from one shared loop into three independent
  per-task loops (`episode_check`, `episode_history_sync`, `film_check`), each
  sleeping its own admin-configurable interval instead of one shared poll period
  — pausing or rescheduling one task no longer affects the others
- `security._cleanup_old_strikes` reads its run interval from `task_runs`
  (admin-editable) instead of a hardcoded 1-hour gate
- Admin Site Settings page (`routers/admin/settings.py`): periodic-task toggles
  removed (moved to the new Periodic Tasks page); links there instead

### Removed

- `EPISODE_CHECK_MINUTES` env var / `Settings.episode_check_minutes` — replaced
  by per-task, admin-editable intervals (`periodic_task_runs.interval_minutes`)
- `site_settings.episode_check_enabled` / `film_check_enabled` / `bans_check_enabled`
  columns (migration `a4e8d0c62f17`) — replaced by `periodic_task_runs.enabled`,
  one independent flag per task instead of three flags shared across four tasks

### Fixed

- Admin dashboard (`routers/admin/dashboard.py`): the tile-grid landing page lost
  its own `.page { max-width: 860px }` override when `routers/admin.py` was split
  into the `routers/admin/` package — the dashboard picked up no width constraint
  at all and the tiles stretched edge-to-edge across the full viewport instead of
  a centered column, with the icon+text layout flipped from stacked to side-by-side;
  restored the original narrow centered layout and vertical tile card
- Admin Invite Codes page: the expiry chip presets (`24 hours`, `7 days`, `30 days`,
  custom) sent the browser's local wall-clock digits for `expires_at`, which the
  server then stored as if they were already UTC (`create_invite` in `routers/admin/invites.py`)
  — codes expired off-by-the-admin's-UTC-offset instead of the chosen duration from
  creation; the form now converts to a true UTC instant before submitting
- Admin Invite Codes page: auto-copy-on-generate silently did nothing because
  `navigator.clipboard` requires a secure context (https/localhost) and the failure
  was swallowed; copy now falls back to an `execCommand('copy')` textarea trick when
  the Clipboard API isn't usable, shared by both the auto-copy and the manual
  per-row Copy buttons

## [0.3.0] - 2026-07-17

### Added

- `site_settings` singleton table: DB-backed runtime settings for all
  anti-abuse tunables and registration flags, editable live from
  `<ADMIN_PATH>/settings` (no restart needed) — see `docs/anti-abuse.md`
  and `src/renar_backend/site_settings.py`
- Admin panel: **Site Settings** tile and page (`GET/POST <ADMIN_PATH>/settings`)
  with toggle controls for registration mode and number inputs for every
  rate-limit/ban threshold
- Admin panel: **Invite Codes** tile and page (`GET/POST <ADMIN_PATH>/invites`);
  generates 32-char random codes with configurable max-uses (1/5/10/25/unlimited/custom)
  and optional expiry; revoke-on-page action marks a code `revoked = true`
- `invite_codes` table: per-code use counting with `FOR UPDATE` serialization
  on concurrent registrations
- `POST /auth/register`: invite-code validation when `site_settings.invite_only`
  is `true` — rejects missing, revoked, expired, or fully-used codes;
  increments `uses` in the same transaction as user creation
- `GET /auth/registration-status` — unauthenticated; returns `registration_open`
  and `invite_only` so the signup screen can decide whether to render an
  invite-code field before the user submits
- `RegistrationStatus` schema (narrow public view of two `site_settings` fields)
- Periodic-task toggles in `site_settings`: `episode_check_enabled`,
  `film_check_enabled`, `bans_check_enabled` — admin can pause any background
  task without code changes; `notifier.py` and `security.py` check these
  before each run
- `backend_version()` in `main.py`: reads installed package metadata on startup,
  falls back to `pyproject.toml` for source checkouts; `app.version` is now
  live rather than a hardcoded string
- `UsageTrackingMiddleware` is now added before `AbuseGuardMiddleware` so
  banned/flooded requests never reach usage tracking (previously reversed)
- Responsive CSS (`_RESPONSIVE_CSS`) and `color-scheme: dark` applied to all
  admin panel pages; native form chrome (date pickers, scrollbars) follows
  the OS dark palette
- `_fmt_ts` reformatted to day-month-year ("16 Jul 2026 HH:MM") for readability
- Migration `b9c3e1f84a2d`: create `site_settings` and `invite_codes` tables
- Migration `ae65f1be8d32`: make `invite_codes.max_uses` nullable (unlimited-use codes)
- Migration `c1e6a4f92d38`: add `episode_check_enabled`, `film_check_enabled`,
  `bans_check_enabled` columns to `site_settings`

### Changed

- Anti-abuse tunables (`rate_limit_per_minute`, `flood_ban_per_minute`,
  `auth_rate_limit_per_minute`, `register_per_hour_per_ip`,
  `login_backoff_threshold`, `login_backoff_account_threshold`,
  `login_backoff_minutes`, `probe_ban_threshold`, `probe_window_minutes`,
  `ban_minutes`, `strike_ban_threshold`) and registration flags
  (`registration_open`) moved from `.env`-only to the `site_settings` DB row;
  `.env` values are now **seed defaults** for fresh deployments only
- `REGISTRATION_OPEN` removed from `.env.example` (handled via admin panel now)
- Rate-limit/ban env vars removed from `.env.example`; replaced with a comment
  pointing to `<ADMIN_PATH>/settings`
- `/svc/bans` docstring clarifies the periodic refresh semantics: only
  permabans are merged on the long-interval re-pull (not temp bans)
- `docs/environment-variables.md`: anti-abuse tunables marked as seed-default-only
- `docs/anti-abuse.md`: DB-backed runtime settings and invite-only registration
  sections added; temp-ban vs permaban periodic-sync rationale expanded
- Registration rejection log lines now include which field clashed
  (username vs email) and the existing user's id

### Fixed

- `invite_codes.max_uses` created as `NOT NULL` in migration `b9c3e1f84a2d`
  then immediately corrected to nullable in `ae65f1be8d32`; the model has no
  Python-side default so callers that pass explicit `None` (unlimited) are
  not silently overridden at flush time

## [0.2.0] - 2026-07-16

### Added

- Premium leaderboard/ranking (`GET /stats/ranking`, `GET /stats/ranking/metrics`):
  pluggable per-metric rankings (starts with total watch time) with
  percentile rank against `app_counters.total_users`
- `users.total_watch_minutes` and `app_counters.total_users` — trigger-maintained
  aggregates backing the ranking endpoints (see `docs/design-decisions.md`)
- `users.has_seen_welcome`, settable via `PATCH /auth/profile`; admin can reset it
  per user (`POST /admin/users/{id}/reset-onboarding`) to re-show onboarding
- `GET /media` pagination (`limit`, `offset`) and a `favorites_only` filter
- Composite index on `media_items (user_id, updated_at)` for library pagination
- Anti-abuse system (`security.py`): honeypot paths, unknown-route probe
  detection, per-IP rate limiting/flood bans, per-account login backoff,
  and persisted repeat-offender strikes that escalate a temporary ban into
  a permanent one (`strikes` / `banned_ips` tables) — see
  `docs/anti-abuse.md` and `docs/environment-variables.md`
- Admin panel (`routers/admin/`, HTML behind HTTP Basic): user manager
  with per-user usage stats, comment manager, ban/strike management
- `GET /media/ratings` (community average rating) and
  `POST /media/{id}/rewatch` (log a rewatch of an item or one episode)
- Per-episode comment scoping alongside the existing per-title threads
- Book support end-to-end (`routers/books.py`, Open Library proxy)
- TVDB fallback lookup (`TVDB_API_KEY`) for TV Time import matching when
  the TMDB crosswalk misses
- `tests/` — pytest suite covering every endpoint's happy and error paths
  against a throwaway SQLite database
- `docs/` — environment variable reference and anti-abuse write-up

### Changed

- Split `media_items` into `titles` (shared metadata) and `library_entries`
  (per-user tracking state), with `WatchEvent` for rewatch history
- Comment payloads include the author's avatar

### Fixed

- Unique constraint on media item identity to prevent duplicate titles
