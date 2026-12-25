<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 13:56:22.015612
+ Revised: 	2026/12/25 13:56:22.015612
-->

# Coverage of the contract

Written by `routes.py` from the server's OpenAPI description and the case files. Do not edit by hand;
the reasons come from `uncovered.json`.

**152 of 152 described routes have at least one case** (1066 cases in all). 0 have none; 86 more calls go to routes the description leaves out.

## Routes with cases

| Route | Cases |
|---|---|
| `GET /auth/username-available` | 8: accounts/sign-up/name-free, accounts/sign-up/name-too-short, accounts/sign-up/name-with-at, accounts/sign-up/name-mixed-alphabets, accounts/sign-up/name-missing, accounts/sign-up/name-taken-other-case, guarded:limits/name-checks/third-check, guarded:limits/name-checks/fourth-check |
| `GET /auth/registration-status` | 6: accounts/sign-up/status, accounts/closed-and-invite-only/status-closed, accounts/closed-and-invite-only/status-invite-only, accounts/no-confirmation/status, guarded:limits/name-checks/sign-up-form-still-answers, guarded:limits/bait/banned-everywhere |
| `POST /auth/turnstile-session` | 1: accounts/human-check-off/session |
| `GET /auth/turnstile-token/{session_id}` | 1: accounts/human-check-off/token-unknown-session |
| `POST /auth/register` | 21: accounts/sign-up/register, accounts/sign-up/register-same-name, accounts/sign-up/register-same-email, accounts/sign-up/register-terms-not-accepted, accounts/sign-up/register-short-password, accounts/sign-up/register-password-over-72-bytes, accounts/sign-up/register-bad-email, accounts/sign-up/register-name-with-at, accounts/sign-up/register-name-too-short, accounts/sign-up/register-empty-body, accounts/sign-up/register-not-json, accounts/closed-and-invite-only/register-closed, accounts/closed-and-invite-only/register-no-invite, accounts/closed-and-invite-only/register-unknown-invite, accounts/closed-and-invite-only/register-with-invite, accounts/closed-and-invite-only/register-invite-used-up, accounts/closed-and-invite-only/register-invite-expired, accounts/no-confirmation/register, guarded:limits/sign-ups/first, guarded:limits/sign-ups/second, guarded:limits/sign-ups/third |
| `POST /auth/login` | 24: accounts/sign-up/sign-in-unconfirmed-in-grace, accounts/sign-up/sign-in-by-email, accounts/sign-up/sign-in-wrong-password, accounts/sign-up/sign-in-unknown-name, accounts/sign-up/sign-in-no-password, accounts/sign-up/sign-in-json-instead-of-form, accounts/grace-over/sign-in-refused, accounts/grace-over/sign-in, accounts/password/old-password-refused, accounts/password/new-password-signs-in, accounts/delete-account/sign-in-cancels, accounts/authenticator/password-step, accounts/authenticator/sign-in-without-code-again, accounts/role-needs-authenticator/password-step, accounts/banned/sign-in-refused, accounts/banned/wrong-password-says-nothing, server/basics/write-from-another-site, server/basics/write-from-the-web-app, server/basics/write-from-the-server-itself, guarded:limits/wrong-passwords/third-wrong-password, guarded:limits/wrong-passwords/fourth-is-refused-unchecked, guarded:limits/wrong-passwords/right-password-waits-too, guarded:limits/sign-in-requests/third, guarded:limits/sign-in-requests/fourth |
| `POST /auth/confirm-email` | 5: accounts/sign-up/confirm-wrong-password, accounts/sign-up/confirm-code-too-short, accounts/sign-up/confirm, accounts/sign-up/confirm-code-used, accounts/grace-over/confirm-with-password |
| `POST /auth/confirm-email-session` | 5: accounts/confirm-signed-in/no-session, accounts/confirm-signed-in/code-too-long, accounts/confirm-signed-in/confirm, accounts/change-address/old-address-approves, accounts/change-address/new-address-confirms |
| `POST /auth/change-unconfirmed-email` | 5: accounts/fix-address-before-confirming/wrong-password, accounts/fix-address-before-confirming/bad-address, accounts/fix-address-before-confirming/address-taken, accounts/fix-address-before-confirming/changed, accounts/fix-address-before-confirming/confirmed-account-refused |
| `POST /auth/change-unconfirmed-email-session` | 3: accounts/confirm-signed-in/change-address-when-confirmed, accounts/fix-address-before-confirming/changed-signed-in, accounts/fix-address-before-confirming/changed-signed-in-no-session |
| `POST /auth/resend-confirmation` | 3: accounts/sign-up/resend-when-confirmed, accounts/fix-address-before-confirming/resend-with-password, accounts/fix-address-before-confirming/resend-wrong-password |
| `POST /auth/resend-confirmation-session` | 5: accounts/confirm-signed-in/resend, accounts/confirm-signed-in/resend-no-session, accounts/confirm-signed-in/resend-when-confirmed, accounts/no-confirmation/may-still-ask-for-a-code, guarded:limits/too-many-code-mails/fourth-resend |
| `GET /auth/me` | 25: accounts/sign-up/me-unconfirmed, accounts/sign-up/me-confirmed, accounts/profile/me, accounts/profile/me-no-session, accounts/profile/me-bad-token, accounts/change-address/me-after, accounts/password/old-session-ended, accounts/password/new-session-works, accounts/delete-account/me-while-pending, accounts/delete-account/me-after-sign-in, accounts/delete-account/me-after-web-page, accounts/authenticator/me-says-on, accounts/authenticator/challenge-is-no-session, accounts/banned/session-refused, accounts/no-confirmation/me, admin/actions/me-premium, admin/actions/old-session-ended-by-new-password, comments/reviews/me-may-review, moderation/account-measures/suspended-session-refused, moderation/account-measures/session-works-again, moderation/account-measures/me-may-review, moderation/account-measures/closed-account-session-ended, premium/style/me-premium, premium/tester/me, guarded:limits/wrong-passwords/other-routes-still-answer |
| `DELETE /auth/me` | 4: accounts/delete-account/no-session, accounts/delete-account/asked, accounts/delete-account/asked-again, accounts/role-needs-authenticator/last-admin-cannot-delete-account |
| `PATCH /auth/profile` | 27: accounts/profile/language, accounts/profile/language-malformed, accounts/profile/preferences, accounts/profile/theme-unknown, accounts/profile/theme-needs-premium, accounts/profile/progress-style-needs-premium, accounts/profile/episode-label-needs-premium, accounts/profile/background-needs-premium, accounts/profile/rename, accounts/profile/rename-own-other-case, accounts/profile/rename-taken, accounts/profile/rename-with-at, accounts/profile/rename-too-short, accounts/profile/avatar, accounts/profile/avatar-crop-outside, accounts/profile/avatar-not-a-picture, accounts/profile/avatar-cleared, accounts/profile/no-session, accounts/change-address/address-taken, accounts/change-address/started, accounts/change-address/cancelled, accounts/change-address/started-again, premium/style/theme, premium/style/background, premium/style/background-cleared, premium/style/theme-switched-off, premium/style/background-switched-off |
| `POST /auth/change_password` | 7: accounts/password/wrong-current, accounts/password/new-too-short, accounts/password/no-session, accounts/password/changed, accounts/authenticator/password-change-needs-code, guarded:limits/wrong-current-password/second-wrong, guarded:limits/wrong-current-password/third-is-refused |
| `POST /auth/me/cancel-deletion` | 3: accounts/delete-account/cancelled, accounts/delete-account/cancel-no-session, accounts/delete-account/cancel-nothing-pending |
| `POST /auth/login/code` | 8: accounts/authenticator/code-step-wrong, accounts/authenticator/code-step-bad-challenge, accounts/authenticator/code-step-no-code, accounts/authenticator/code-step-same-step-as-set-up, accounts/authenticator/code-step, accounts/authenticator/code-step-challenge-spent, accounts/authenticator/code-step-recovery-code, accounts/role-needs-authenticator/code-step-refuses-set-up-challenge |
| `POST /auth/authenticator/begin` | 6: accounts/authenticator/begin-no-password, accounts/authenticator/begin-wrong-password, accounts/authenticator/begin-no-session, accounts/authenticator/begin, accounts/authenticator/begin-when-on, accounts/role-needs-authenticator/begin-with-challenge |
| `POST /auth/authenticator/confirm` | 5: accounts/authenticator/confirm-before-begin, accounts/authenticator/confirm-wrong-code, accounts/authenticator/confirm-code-too-long, accounts/authenticator/confirm, accounts/role-needs-authenticator/confirm-with-challenge |
| `GET /auth/authenticator` | 5: accounts/authenticator/status-off, accounts/authenticator/status-no-session, accounts/authenticator/status-on, accounts/authenticator/status-one-code-used, accounts/role-needs-authenticator/status |
| `POST /auth/authenticator/recovery-codes` | 3: accounts/authenticator/recovery-codes-when-off, accounts/authenticator/recovery-codes-wrong-code, accounts/authenticator/recovery-codes-new |
| `POST /auth/authenticator/disable` | 5: accounts/authenticator/disable-when-off, accounts/authenticator/disable-wrong-code, accounts/authenticator/disable-no-session, accounts/authenticator/disable, accounts/role-needs-authenticator/disable-refused |
| `GET /media/reviews` | 8: comments/reviews/none, comments/reviews/list, comments/reviews/list-by-name, comments/reviews/list-no-title, comments/reviews/list-no-session, comments/reviews/list-with-reactions, comments/reviews/list-says-reported, moderation/reported-content/reviews-after |
| `POST /media/reviews` | 10: comments/reviews/write, comments/reviews/write-second-for-the-title, comments/reviews/write-by-name, comments/reviews/write-not-whitelisted, comments/reviews/write-rating-zero, comments/reviews/write-empty, comments/reviews/write-over-10000, comments/reviews/write-no-title, comments/reviews/write-no-such-title, comments/reviews/write-no-session |
| `PATCH /media/reviews/{review_id}` | 5: comments/reviews/edit, comments/reviews/edit-only-the-text, comments/reviews/edit-someone-elses, comments/reviews/edit-missing, comments/reviews/edit-no-session |
| `DELETE /media/reviews/{review_id}` | 4: comments/reviews/delete-someone-elses, comments/reviews/delete, comments/reviews/delete-again, comments/reviews/delete-no-session |
| `POST /media/reviews/{review_id}/like` | 4: comments/reviews/like, comments/reviews/like-twice, comments/reviews/like-missing, comments/reviews/like-no-session |
| `DELETE /media/reviews/{review_id}/like` | 2: comments/reviews/unlike-nothing, comments/reviews/unlike-no-session |
| `POST /media/reviews/{review_id}/dislike` | 3: comments/reviews/dislike-replaces-like, comments/reviews/dislike-missing, comments/reviews/dislike-no-session |
| `DELETE /media/reviews/{review_id}/dislike` | 2: comments/reviews/undislike, comments/reviews/undislike-no-session |
| `POST /media/reviews/{review_id}/report` | 4: comments/reviews/report, comments/reviews/report-own, comments/reviews/report-missing, comments/reviews/report-no-session |
| `DELETE /media/reviews/{review_id}/report` | 2: comments/reviews/take-report-back, comments/reviews/take-report-back-no-session |
| `GET /catalog/search` | 12: catalogue/search-and-feeds/films, catalogue/search-and-feeds/series, catalogue/search-and-feeds/books, catalogue/search-and-feeds/in-galician, catalogue/search-and-feeds/nothing-found, catalogue/search-and-feeds/no-query, catalogue/search-and-feeds/blank-query, catalogue/search-and-feeds/no-type, catalogue/search-and-feeds/unknown-type, catalogue/search-and-feeds/unknown-language, catalogue/search-and-feeds/no-session, library/custom-pictures/search-shows-own-poster |
| `GET /catalog/trending` | 5: catalogue/search-and-feeds/trending-films, catalogue/search-and-feeds/trending-series, catalogue/search-and-feeds/trending-books, catalogue/search-and-feeds/trending-no-type, catalogue/search-and-feeds/trending-no-session |
| `GET /catalog/popular` | 5: catalogue/search-and-feeds/popular-films, catalogue/search-and-feeds/popular-series, catalogue/search-and-feeds/popular-books, catalogue/search-and-feeds/popular-unknown-type, catalogue/search-and-feeds/popular-no-session |
| `GET /catalog/{title_id}` | 9: catalogue/title-page/film, catalogue/title-page/series, catalogue/title-page/book, catalogue/title-page/film-in-galician, catalogue/title-page/missing, catalogue/title-page/zero, catalogue/title-page/not-a-number, catalogue/title-page/unknown-language, catalogue/title-page/no-session |
| `GET /catalog/{title_id}/credits` | 5: catalogue/title-page/people-of-a-series, catalogue/title-page/people-of-a-film, catalogue/title-page/people-of-a-book, catalogue/title-page/people-missing-title, catalogue/title-page/people-no-session |
| `GET /catalog/{title_id}/seasons/{season}` | 7: catalogue/title-page/season, catalogue/title-page/season-in-spanish, catalogue/title-page/season-not-there, catalogue/title-page/season-of-a-film, catalogue/title-page/season-of-a-book, catalogue/title-page/season-negative, catalogue/title-page/season-no-session |
| `GET /catalog/{title_id}/artwork` | 6: catalogue/title-page/posters, catalogue/title-page/backdrops, catalogue/title-page/artwork-unknown-kind, catalogue/title-page/artwork-of-a-book, catalogue/title-page/artwork-missing-title, catalogue/title-page/artwork-no-session |
| `GET /catalog/{title_id}/seasons/{season}/episodes/{episode}/stills` | 3: catalogue/title-page/stills, catalogue/title-page/stills-of-a-film, catalogue/title-page/stills-no-session |
| `GET /catalog/{title_id}/adaptations` | 5: catalogue/title-page/screens-of-a-book, catalogue/title-page/books-of-a-film, catalogue/title-page/film-based-on-nothing, catalogue/title-page/adaptations-missing-title, catalogue/title-page/adaptations-no-session |
| `GET /catalog/{title_id}/editions` | 7: catalogue/title-page/editions, catalogue/title-page/editions-spanish-first, catalogue/title-page/editions-past-the-end, catalogue/title-page/editions-negative-offset, catalogue/title-page/editions-of-a-film, catalogue/title-page/editions-missing-title, catalogue/title-page/editions-no-session |
| `GET /catalog/isbn/{isbn}` | 7: catalogue/title-page/isbn, catalogue/title-page/isbn-with-hyphens, catalogue/title-page/isbn-bad-check-digit, catalogue/title-page/isbn-not-digits, catalogue/title-page/isbn-unknown, catalogue/title-page/isbn-too-long, catalogue/title-page/isbn-no-session |
| `GET /images/titles/{title_id}/poster` | 7: catalogue/pictures/poster, catalogue/pictures/poster-small, catalogue/pictures/poster-original, catalogue/pictures/poster-unknown-size, catalogue/pictures/poster-of-a-book, catalogue/pictures/poster-missing-title, catalogue/pictures/poster-zero |
| `GET /images/titles/{title_id}/backdrop` | 2: catalogue/pictures/backdrop, catalogue/pictures/backdrop-title-has-none |
| `GET /images/titles/{title_id}/seasons/{season}/episodes/{episode}/still` | 3: catalogue/pictures/still, catalogue/pictures/still-no-such-episode, catalogue/pictures/still-episode-zero |
| `GET /images/people/{person_id}` | 1: catalogue/pictures/person-missing |
| `GET /images/artwork/{artwork_id}` | 2: catalogue/pictures/artwork, catalogue/pictures/artwork-unknown |
| `GET /images/covers/{cover_id}` | 2: catalogue/pictures/cover, catalogue/pictures/cover-unknown |
| `GET /images/editions/{edition_id}` | 2: catalogue/pictures/edition-cover, catalogue/pictures/edition-cover-missing |
| `GET /media` | 23: library/save-and-list/list-empty, library/save-and-list/list, library/save-and-list/list-films, library/save-and-list/list-completed, library/save-and-list/list-favourites, library/save-and-list/list-search, library/save-and-list/list-search-percent-is-literal, library/save-and-list/list-in-galician, library/save-and-list/list-unknown-language, library/save-and-list/list-second-page, library/save-and-list/list-limit-capped-for-free-accounts, library/save-and-list/list-limit-zero, library/save-and-list/list-limit-over-500, library/save-and-list/list-negative-offset, library/save-and-list/list-unknown-status, library/save-and-list/list-by-last-watched, library/save-and-list/list-no-session, library/save-and-list/list-after, library/books/list-books, premium/tester/library-page-of-a-premium-account, transfers/import-from-tv-time/library-after, transfers/export-and-import-back/library-brought-back, transfers/export-while-suspended/anything-else-is-refused |
| `POST /media` | 20: library/save-and-list/save-film, library/save-and-list/save-film-twice, library/save-and-list/save-series, library/save-and-list/save-book, library/save-and-list/save-unknown-to-catalogue, library/save-and-list/save-neither-id-nor-title, library/save-and-list/save-no-such-title, library/save-and-list/save-title-of-another-type, library/save-and-list/save-unknown-status, library/save-and-list/save-unknown-type, library/save-and-list/save-rating-zero, library/save-and-list/save-rating-over-100, library/save-and-list/save-notes-too-long, library/save-and-list/save-poster-from-elsewhere, library/save-and-list/save-title-id-too-big, library/save-and-list/save-no-session, library/books/save-reading, library/books/save-by-isbn, library/books/save-bad-isbn, library/books/save-own-book |
| `GET /media/keys` | 2: library/save-and-list/keys, library/save-and-list/keys-no-session |
| `GET /media/by-title/{title_id}` | 4: library/save-and-list/by-title, library/save-and-list/by-title-not-saved, library/save-and-list/by-title-zero, library/save-and-list/by-title-no-session |
| `GET /media/ratings` | 6: library/community-grades/film, library/community-grades/series, library/community-grades/by-type-and-name, library/community-grades/nothing-named, library/community-grades/no-such-title, library/community-grades/no-session |
| `POST /media/ratings/batch` | 3: library/community-grades/batch, library/community-grades/batch-empty, library/community-grades/batch-no-session |
| `GET /media/episode-ratings` | 5: library/community-grades/episode, library/community-grades/episode-nobody-graded, library/community-grades/episode-of-a-film, library/community-grades/episode-no-season, library/community-grades/episode-no-session |
| `GET /media/episode-ratings/show` | 4: library/community-grades/every-episode, library/community-grades/every-episode-of-a-film, library/community-grades/every-episode-no-title, library/community-grades/every-episode-no-session |
| `GET /media/{item_id}/status-history` | 5: library/save-and-list/history, library/save-and-list/history-first-only, library/save-and-list/history-limit-over-200, library/save-and-list/history-missing, library/save-and-list/history-no-session |
| `GET /media/{item_id}` | 11: library/save-and-list/read, library/save-and-list/read-series, library/save-and-list/read-book, library/save-and-list/read-own-title, library/save-and-list/read-someone-elses, library/save-and-list/read-missing, library/save-and-list/read-not-a-number, library/save-and-list/read-id-too-big-for-the-database, library/save-and-list/read-no-session, library/episodes/entry-with-season-grade, library/rewatches-dates-places/entry-after |
| `PATCH /media/{item_id}` | 22: library/save-and-list/change, library/save-and-list/change-clear-rating, library/save-and-list/change-nothing, library/save-and-list/change-status-null, library/save-and-list/change-rating-over-100, library/save-and-list/change-someone-elses, library/save-and-list/change-missing, library/save-and-list/change-no-session, library/save-and-list/link-own-title-already-linked, library/episodes/finish-the-series, library/books/pages, library/books/pages-negative, library/books/pages-null, library/books/pick-edition, library/books/pick-edition-by-isbn, library/books/pick-edition-both-ways, library/books/pick-edition-isbn-null, library/books/pick-edition-of-another-book, library/books/pick-edition-unknown-isbn, library/books/own-page-count, library/books/clear-edition, library/books/finish |
| `DELETE /media/{item_id}` | 4: library/save-and-list/remove-someone-elses, library/save-and-list/remove, library/save-and-list/remove-again, library/save-and-list/remove-no-session |
| `PUT /media/{item_id}/poster` | 10: library/custom-pictures/poster-from-catalogue, library/custom-pictures/poster-uploaded, library/custom-pictures/poster-two-sources, library/custom-pictures/poster-no-source, library/custom-pictures/poster-empty-upload, library/custom-pictures/poster-not-from-catalogue, library/custom-pictures/poster-not-a-picture, library/custom-pictures/poster-needs-premium, library/custom-pictures/poster-missing-entry, library/custom-pictures/poster-no-session |
| `DELETE /media/{item_id}/poster` | 4: library/custom-pictures/poster-cleared, library/custom-pictures/poster-cleared-without-premium, library/custom-pictures/poster-clear-missing-entry, library/custom-pictures/poster-clear-no-session |
| `PUT /media/{item_id}/backdrop` | 6: library/custom-pictures/backdrop-from-catalogue, library/custom-pictures/backdrop-uploaded, library/custom-pictures/backdrop-no-source, library/custom-pictures/backdrop-needs-premium, library/custom-pictures/backdrop-missing-entry, library/custom-pictures/backdrop-no-session |
| `DELETE /media/{item_id}/backdrop` | 3: library/custom-pictures/backdrop-cleared, library/custom-pictures/backdrop-clear-missing-entry, library/custom-pictures/backdrop-clear-no-session |
| `PUT /media/{item_id}/episodes/{season}/{episode}/still` | 5: library/custom-pictures/still-uploaded, library/custom-pictures/still-on-a-film, library/custom-pictures/still-no-source, library/custom-pictures/still-needs-premium, library/custom-pictures/still-no-session |
| `DELETE /media/{item_id}/episodes/{season}/{episode}/still` | 3: library/custom-pictures/still-cleared, library/custom-pictures/still-clear-missing-entry, library/custom-pictures/still-clear-no-session |
| `GET /media/{item_id}/episodes` | 7: library/episodes/none-watched, library/episodes/watched-list, library/episodes/watched-list-of-a-film, library/episodes/watched-list-missing-entry, library/episodes/watched-list-no-session, library/episodes/watched-list-after-finishing, library/books/episodes-of-a-book |
| `POST /media/{item_id}/rewatch` | 9: library/rewatches-dates-places/rewatch, library/rewatches-dates-places/rewatch-now, library/rewatches-dates-places/rewatch-before-finishing, library/rewatches-dates-places/rewatch-season-alone, library/rewatches-dates-places/rewatch-episode, library/rewatches-dates-places/rewatch-episode-not-watched, library/rewatches-dates-places/rewatch-missing-entry, library/rewatches-dates-places/rewatch-no-session, library/books/read-again |
| `DELETE /media/{item_id}/rewatch` | 6: library/rewatches-dates-places/undo-rewatch, library/rewatches-dates-places/undo-rewatch-none-left, library/rewatches-dates-places/undo-episode-rewatch, library/rewatches-dates-places/undo-rewatch-season-alone, library/rewatches-dates-places/undo-rewatch-no-body, library/rewatches-dates-places/undo-rewatch-no-session |
| `GET /media/{item_id}/rewatch-events` | 7: library/rewatches-dates-places/watches, library/rewatches-dates-places/watches-of-an-episode, library/rewatches-dates-places/watches-season-alone, library/rewatches-dates-places/watches-limit-over-200, library/rewatches-dates-places/watches-missing-entry, library/rewatches-dates-places/watches-no-session, library/rewatches-dates-places/watches-after-edits |
| `DELETE /media/{item_id}/rewatch-events/{event_id}` | 3: library/rewatches-dates-places/remove-a-watch, library/rewatches-dates-places/remove-a-watch-again, library/rewatches-dates-places/remove-a-watch-no-session |
| `PATCH /media/{item_id}/rewatch-events/{event_id}` | 5: library/rewatches-dates-places/grade-a-watch, library/rewatches-dates-places/clear-a-watch-grade, library/rewatches-dates-places/grade-a-watch-over-100, library/rewatches-dates-places/grade-a-missing-watch, library/rewatches-dates-places/grade-a-watch-no-session |
| `PATCH /media/{item_id}/watch-date` | 10: library/rewatches-dates-places/first-watch-date, library/rewatches-dates-places/first-watch-date-without-zone, library/rewatches-dates-places/first-watch-date-in-the-future, library/rewatches-dates-places/first-watch-date-not-watched, library/rewatches-dates-places/first-watch-date-series-needs-episode, library/rewatches-dates-places/first-watch-date-season-alone, library/rewatches-dates-places/episode-watch-date, library/rewatches-dates-places/episode-watch-date-not-watched, library/rewatches-dates-places/watch-date-missing-entry, library/rewatches-dates-places/watch-date-no-session |
| `PATCH /media/{item_id}/rewatch-events/{event_id}/date` | 5: library/rewatches-dates-places/date-a-watch, library/rewatches-dates-places/date-a-watch-before-the-first, library/rewatches-dates-places/date-a-watch-without-zone, library/rewatches-dates-places/date-a-missing-watch, library/rewatches-dates-places/date-a-watch-no-session |
| `PUT /media/{item_id}/watch-place` | 9: library/rewatches-dates-places/first-watch-place, library/rewatches-dates-places/first-watch-place-on-a-service, library/rewatches-dates-places/first-watch-place-unknown-screen, library/rewatches-dates-places/first-watch-place-unknown-service, library/rewatches-dates-places/first-watch-place-unknown-field, library/rewatches-dates-places/first-watch-place-not-watched, library/rewatches-dates-places/episode-watch-place, library/rewatches-dates-places/watch-place-series-needs-episode, library/rewatches-dates-places/watch-place-no-session |
| `PUT /media/{item_id}/rewatch-events/{event_id}/place` | 5: library/rewatches-dates-places/place-a-watch, library/rewatches-dates-places/place-a-watch-cleared, library/rewatches-dates-places/place-a-watch-with-episode, library/rewatches-dates-places/place-a-missing-watch, library/rewatches-dates-places/place-a-watch-no-session |
| `PUT /media/{item_id}/episodes/{season}/{episode}` | 14: library/episodes/watch-now, library/episodes/watch-on-a-date, library/episodes/regrade, library/episodes/grade-left-out-clears-it, library/episodes/unwatch, library/episodes/watch-rating-over-100, library/episodes/watch-date-without-zone, library/episodes/watch-date-in-the-future, library/episodes/watch-date-before-1900, library/episodes/watch-offset-out-of-range, library/episodes/watch-bad-offset-header-is-ignored, library/episodes/watch-on-a-film, library/episodes/watch-missing-entry, library/episodes/watch-no-session |
| `POST /media/{item_id}/episodes/bulk` | 7: library/episodes/bulk-rest-of-season, library/episodes/bulk-no-episodes, library/episodes/bulk-no-season, library/episodes/bulk-on-a-film, library/episodes/bulk-missing-entry, library/episodes/bulk-no-session, library/episodes/bulk-unwatch-season-two |
| `PUT /media/{item_id}/seasons/{season}/rating` | 6: library/episodes/season-not-finished-cannot-be-graded, library/episodes/grade-season, library/episodes/grade-season-zero, library/episodes/grade-season-of-a-film, library/episodes/grade-season-missing-entry, library/episodes/grade-season-no-session |
| `DELETE /media/{item_id}/seasons/{season}/rating` | 3: library/episodes/clear-season-grade, library/episodes/clear-season-grade-again, library/episodes/clear-season-grade-no-session |
| `GET /stats` | 5: stats/totals-and-diary/nothing-yet, stats/totals-and-diary/totals, stats/totals-and-diary/totals-on-the-callers-clock, stats/totals-and-diary/totals-offset-out-of-range, stats/totals-and-diary/totals-no-session |
| `GET /stats/ranking/metrics` | 4: stats/ranking/metrics, stats/ranking/metrics-needs-premium, stats/ranking/metrics-no-session, stats/ranking/metrics-switched-off |
| `GET /stats/ranking` | 6: stats/ranking/best-metric, stats/ranking/one-metric, stats/ranking/unknown-metric, stats/ranking/needs-premium, stats/ranking/no-session, stats/ranking/switched-off |
| `GET /streaming/providers` | 6: catalogue/streaming-services/all, catalogue/streaming-services/one-country-first, catalogue/streaming-services/two-countries, catalogue/streaming-services/not-a-country-code, catalogue/streaming-services/too-many-countries, catalogue/streaming-services/no-session |
| `GET /badges/catalog` | 2: stats/badges/catalogue-needs-no-session, guarded:limits/every-request/over-the-ceiling |
| `GET /badges/mine` | 3: stats/badges/shelf-empty, stats/badges/shelf, stats/badges/shelf-no-session |
| `GET /badges/unseen` | 3: stats/badges/unseen, stats/badges/unseen-no-session, stats/badges/unseen-after |
| `POST /badges/seen` | 5: stats/badges/seen, stats/badges/seen-none, stats/badges/seen-id-zero, stats/badges/seen-no-list, stats/badges/seen-no-session |
| `GET /badges/progress` | 4: stats/badges/progress, stats/badges/progress-needs-premium, stats/badges/progress-no-session, stats/badges/progress-switched-off |
| `PUT /badges/showcase` | 6: stats/badges/showcase-none, stats/badges/showcase-not-earned, stats/badges/showcase-too-many, stats/badges/showcase-needs-premium, stats/badges/showcase-no-session, stats/badges/showcase-switched-off |
| `GET /users/{user_id}/badges` | 4: social/suspended-account/badges, stats/badges/shelf-of-another, stats/badges/shelf-of-missing, stats/badges/shelf-of-another-no-session |
| `GET /users/blocked` | 3: social/blocking/none-blocked, social/blocking/blocked, social/blocking/blocked-no-session |
| `POST /users/{user_id}/block` | 5: social/blocking/block, social/blocking/block-twice, social/blocking/block-oneself, social/blocking/block-missing, social/blocking/block-no-session |
| `DELETE /users/{user_id}/block` | 3: social/blocking/unblock, social/blocking/unblock-twice, social/blocking/unblock-no-session |
| `GET /users/search` | 7: social/profiles-and-following/search, social/profiles-and-following/search-nobody, social/profiles-and-following/search-no-query, social/profiles-and-following/search-query-over-50, social/profiles-and-following/search-no-session, social/blocking/search-leaves-blocked-out, social/suspended-account/search-leaves-it-out |
| `GET /users/{user_id}` | 15: moderation/account-measures/suspended-profile-gone, moderation/account-measures/closed-account-is-gone, premium/style/profile-shows-the-flair, premium/style/profile-while-switched-off, social/profiles-and-following/profile, social/profiles-and-following/profile-own, social/profiles-and-following/profile-missing, social/profiles-and-following/profile-zero, social/profiles-and-following/profile-no-session, social/profiles-and-following/profile-followed, social/blocking/blocked-profile-from-blocker, social/blocking/blocker-profile-from-blocked, social/blocking/profile-after-unblock, social/reporting-a-profile/profile-says-reported, social/suspended-account/profile |
| `POST /users/{user_id}/follow` | 7: social/profiles-and-following/follow, social/profiles-and-following/follow-twice, social/profiles-and-following/follow-oneself, social/profiles-and-following/follow-missing, social/profiles-and-following/follow-no-session, social/blocking/follow-across-a-block, social/suspended-account/follow |
| `DELETE /users/{user_id}/follow` | 3: social/profiles-and-following/unfollow, social/profiles-and-following/unfollow-twice, social/profiles-and-following/unfollow-no-session |
| `POST /users/{user_id}/report` | 6: social/reporting-a-profile/report, social/reporting-a-profile/report-twice, social/reporting-a-profile/report-oneself, social/reporting-a-profile/report-missing, social/reporting-a-profile/report-reason-over-500, social/reporting-a-profile/report-no-session |
| `DELETE /users/{user_id}/report` | 3: social/reporting-a-profile/take-back, social/reporting-a-profile/take-back-twice, social/reporting-a-profile/take-back-no-session |
| `GET /users/{user_id}/following` | 5: social/profiles-and-following/following, social/profiles-and-following/following-of-missing, social/profiles-and-following/following-no-session, social/blocking/following-lost-the-blocked, social/suspended-account/following-leaves-it-out |
| `GET /users/{user_id}/followers` | 5: social/profiles-and-following/followers, social/profiles-and-following/followers-one-a-page, social/profiles-and-following/followers-limit-over-500, social/profiles-and-following/followers-no-session, social/suspended-account/followers |
| `GET /users/{user_id}/media` | 5: social/profiles-and-following/library-of-another, social/profiles-and-following/library-of-missing, social/profiles-and-following/library-no-session, social/blocking/blocker-library-from-blocked, social/suspended-account/library |
| `GET /feed` | 5: social/profiles-and-following/feed, social/profiles-and-following/feed-follows-nobody, social/profiles-and-following/feed-limit-zero, social/profiles-and-following/feed-no-session, social/profiles-and-following/feed-after-unfollow |
| `GET /comments` | 19: comments/comments/none, comments/comments/thread, comments/comments/thread-oldest-first, comments/comments/thread-one-a-page, comments/comments/thread-of-an-episode, comments/comments/thread-of-the-series, comments/comments/thread-by-name, comments/comments/thread-season-alone, comments/comments/thread-season-of-a-film, comments/comments/thread-unknown-sort, comments/comments/thread-nothing-named, comments/comments/thread-no-such-title, comments/comments/thread-no-session, comments/comments/thread-says-reported, comments/comments/thread-after-delete, comments/comments/thread-at-the-end, comments/blocked-commenters/thread-from-the-blocker, moderation/reported-content/thread-after, transfers/export-and-import-back/comments-brought-back |
| `POST /comments` | 18: comments/comments/post, comments/comments/post-second, comments/comments/reply, comments/comments/reply-to-reply, comments/comments/post-on-episode, comments/comments/post-on-series, comments/comments/post-by-name, comments/comments/post-empty, comments/comments/post-over-2000, comments/comments/post-season-on-a-film, comments/comments/post-season-alone, comments/comments/post-title-of-another-type, comments/comments/post-no-such-title, comments/comments/post-neither-id-nor-name, comments/comments/reply-to-missing, comments/comments/reply-in-another-thread, comments/comments/post-no-session, comments/blocked-commenters/reply-across-the-block |
| `DELETE /comments/{comment_id}` | 6: comments/comments/delete-someone-elses, comments/comments/delete-with-replies, comments/comments/delete-without-replies, comments/comments/delete-again, comments/comments/delete-missing, comments/comments/delete-no-session |
| `POST /comments/{comment_id}/like` | 6: comments/comments/like, comments/comments/like-twice, comments/comments/like-own, comments/comments/like-missing, comments/comments/like-no-session, comments/blocked-commenters/like-across-the-block |
| `DELETE /comments/{comment_id}/like` | 3: comments/comments/unlike, comments/comments/unlike-nothing, comments/comments/unlike-no-session |
| `POST /comments/{comment_id}/dislike` | 3: comments/comments/dislike-replaces-like, comments/comments/dislike-missing, comments/comments/dislike-no-session |
| `DELETE /comments/{comment_id}/dislike` | 2: comments/comments/undislike, comments/comments/undislike-no-session |
| `POST /comments/{comment_id}/report` | 5: comments/comments/report, comments/comments/report-without-reason, comments/comments/report-own, comments/comments/report-missing, comments/comments/report-no-session |
| `DELETE /comments/{comment_id}/report` | 2: comments/comments/take-report-back, comments/comments/take-report-back-no-session |
| `GET /lists` | 8: lists/lists/none, lists/lists/all, lists/lists/all-one-a-page, lists/lists/all-limit-zero, lists/lists/all-no-session, lists/lists/someone-elses-are-not-listed, lists/lists/all-after, transfers/export-and-import-back/lists-brought-back |
| `POST /lists` | 6: lists/lists/create, lists/lists/create-second, lists/lists/create-blank-name, lists/lists/create-name-over-100, lists/lists/create-no-name, lists/lists/create-no-session |
| `GET /lists/{list_id}` | 6: lists/lists/read-empty, lists/lists/read-someone-elses, lists/lists/read-missing, lists/lists/read-not-a-number, lists/lists/read-no-session, lists/lists/read-filled |
| `PATCH /lists/{list_id}` | 5: lists/lists/rename, lists/lists/rename-blank, lists/lists/rename-someone-elses, lists/lists/rename-missing, lists/lists/rename-no-session |
| `DELETE /lists/{list_id}` | 4: lists/lists/delete-someone-elses, lists/lists/delete, lists/lists/delete-again, lists/lists/delete-no-session |
| `POST /lists/{list_id}/items` | 11: lists/lists/add-film, lists/lists/add-series, lists/lists/add-book, lists/lists/add-by-name, lists/lists/add-twice, lists/lists/add-title-of-another-type, lists/lists/add-no-such-title, lists/lists/add-neither-id-nor-name, lists/lists/add-to-someone-elses, lists/lists/add-to-missing, lists/lists/add-no-session |
| `DELETE /lists/{list_id}/items/{item_id}` | 5: lists/lists/take-out, lists/lists/take-out-again, lists/lists/take-out-of-another-list, lists/lists/take-out-of-someone-elses, lists/lists/take-out-no-session |
| `PUT /lists/{list_id}/items/reorder` | 6: lists/lists/reorder, lists/lists/reorder-one-missing, lists/lists/reorder-one-twice, lists/lists/reorder-empty, lists/lists/reorder-someone-elses, lists/lists/reorder-no-session |
| `GET /notifications` | 7: notifications/notifications/none, notifications/notifications/all, notifications/notifications/one-a-page, notifications/notifications/limit-over-500, notifications/notifications/no-session, notifications/notifications/only-unread, notifications/notifications/none-left |
| `DELETE /notifications` | 2: notifications/notifications/delete-all-no-session, notifications/notifications/delete-all |
| `GET /notifications/unread_count` | 5: notifications/notifications/none-unread, notifications/notifications/unread-count, notifications/notifications/unread-count-no-session, notifications/notifications/unread-count-after-one, notifications/notifications/unread-count-after-all |
| `POST /notifications/{notification_id}/read` | 5: notifications/notifications/read-one, notifications/notifications/read-one-twice, notifications/notifications/read-someone-elses, notifications/notifications/read-missing, notifications/notifications/read-no-session |
| `POST /notifications/read_all` | 2: notifications/notifications/read-all, notifications/notifications/read-all-no-session |
| `DELETE /notifications/{notification_id}` | 4: notifications/notifications/delete-one, notifications/notifications/delete-one-again, notifications/notifications/delete-someone-elses, notifications/notifications/delete-no-session |
| `GET /events` | 2: notifications/notifications/events-no-session, notifications/notifications/events-bad-token |
| `GET /images/{hash_}` | 2: catalogue/pictures/stored-file-unknown, catalogue/pictures/stored-file-not-a-hash |
| `GET /upcoming` | 7: stats/upcoming/nothing-coming, stats/upcoming/in-three-days, stats/upcoming/only-series, stats/upcoming/only-films, stats/upcoming/unknown-status, stats/upcoming/limit-zero, stats/upcoming/no-session |
| `GET /upcoming/history` | 5: stats/upcoming/history, stats/upcoming/history-before-a-day, stats/upcoming/history-not-a-day, stats/upcoming/history-limit-over-100, stats/upcoming/history-no-session |
| `GET /diary` | 17: stats/totals-and-diary/diary-empty, stats/totals-and-diary/diary, stats/totals-and-diary/diary-second-page, stats/totals-and-diary/diary-films, stats/totals-and-diary/diary-episodes, stats/totals-and-diary/diary-books, stats/totals-and-diary/diary-between-days, stats/totals-and-diary/diary-day-on-the-callers-clock, stats/totals-and-diary/diary-in-galician, stats/totals-and-diary/diary-from-after-to, stats/totals-and-diary/diary-not-a-day, stats/totals-and-diary/diary-unknown-type, stats/totals-and-diary/diary-page-zero, stats/totals-and-diary/diary-page-size-too-big, stats/totals-and-diary/diary-unknown-language, stats/totals-and-diary/diary-no-session, transfers/import-from-tv-time/diary-after |
| `GET /import/sources` | 1: transfers/import-from-tv-time/sources-need-no-session |
| `POST /import` | 6: transfers/import-from-tv-time/not-an-export, transfers/import-from-tv-time/claimed-as-another-kind, transfers/import-from-tv-time/no-file, transfers/import-from-tv-time/no-session, transfers/import-from-tv-time/started, transfers/export-and-import-back/import-started |
| `GET /import/status` | 4: transfers/import-from-tv-time/status-before, transfers/import-from-tv-time/status-no-session, transfers/import-from-tv-time/finished, transfers/export-and-import-back/import-finished |
| `POST /export/data` | 4: transfers/export-and-import-back/ask-no-session, transfers/export-and-import-back/ask, transfers/export-and-import-back/ask-again-too-soon, transfers/export-while-suspended/ask |
| `GET /export/data/status` | 4: transfers/export-and-import-back/status-never-asked, transfers/export-and-import-back/status-no-session, transfers/export-and-import-back/ready, transfers/export-while-suspended/ready |
| `GET /export/data/download` | 5: transfers/export-and-import-back/download-nothing-ready, transfers/export-and-import-back/download-no-session, transfers/export-and-import-back/download, transfers/export-and-import-back/download-of-another-account, transfers/export-while-suspended/download |
| `GET /premium/palette` | 2: premium/style/palette, premium/style/palette-no-session |
| `PATCH /premium/style` | 13: premium/style/colours, premium/style/countdown-colours, premium/style/countdown-colours-merge, premium/style/status-colours, premium/style/clear-one, premium/style/nothing-sent, premium/style/not-a-colour, premium/style/short-hex, premium/style/unknown-countdown-tier, premium/style/unknown-status, premium/style/needs-premium, premium/style/no-session, premium/style/style-switched-off |
| `POST /premium/verification-request` | 5: premium/verified-badge-request/ask, premium/verified-badge-request/ask-twice, premium/verified-badge-request/ask-needs-premium, premium/verified-badge-request/ask-no-session, premium/verified-badge-request/ask-switched-off |
| `DELETE /premium/verification-request` | 3: premium/verified-badge-request/withdraw, premium/verified-badge-request/withdraw-nothing, premium/verified-badge-request/withdraw-no-session |
| `GET /app-releases/latest` | 7: server/app-releases/none-yet, server/app-releases/latest, server/app-releases/latest-unsigned, server/app-releases/latest-platform-without-release, server/app-releases/latest-unknown-platform, server/app-releases/latest-no-platform, server/app-releases/latest-after-delete |
| `GET /app-releases/{release_id}/download` | 3: server/app-releases/download, server/app-releases/download-missing, server/app-releases/download-not-a-number |
| `GET /svc/bans` | 5: server/service-routes/no-secret, server/service-routes/wrong-secret, server/service-routes/none, server/service-routes/all, guarded:limits/wrong-service-secret/sixth-wrong-secret |
| `POST /svc/bans` | 6: server/service-routes/ban, server/service-routes/ban-twice, server/service-routes/ban-ipv6-canonical, server/service-routes/ban-not-an-address, server/service-routes/ban-no-reason, server/service-routes/ban-no-secret |
| `POST /svc/strikes` | 3: server/service-routes/strike, server/service-routes/strike-not-an-address, server/service-routes/strike-no-secret |
| `GET /` | 1: server/basics/root |
| `GET /health` | 7: server/basics/health, server/basics/read-from-the-web-app, guarded:limits/every-request/health-is-never-counted, guarded:limits/bait/still-welcome, guarded:limits/bait/banned-for-good, guarded:limits/probing/banned-for-a-while, guarded:limits/wrong-service-secret/banned-for-a-while |

## Routes without a case

| Route | Why |
|---|---|

## Covered in part

Routes with cases that still leave an answer out.

| Where | What is left out, and why |
|---|---|
| `GET /events` | Only the refusals without a session: the stream never ends, so its events (and the 429 past ten streams) are not recorded. |
| `POST /import` | Not the 409 while another import runs, the 413 for a file too large to read, the 429 when every upload slot is taken, nor the 503 when the reader can't start: each needs a race or a file of hundreds of megabytes. |
| `POST /export/data` | Not the 409 while an export is still being built: the build of a small account ends before a second request can be sent. |
| `GET /catalog/search` | Not the answers with an outside catalogue down (502 for books, the stored titles for films): the fake catalogues never fail. |
| `GET /catalog/{title_id}/adaptations` | Not the 503 with Wikidata down nor the 502 with Open Library down, for the same reason. |
| `GET /streaming/providers` | Not the stored-copy answer marked X-Catalog-Partial, for the same reason. |
| `GET /images/titles/{title_id}/poster` | Not the 429 after too many new pictures from one address (a budget of hundreds). |
| `GET /app-releases/{release_id}/download` | Not the 500 when the stored file is missing from the disk. |
| `POST /media` | Not the 409s of linking an entry to a catalogue title the account already tracks. |
| `POST /comments` | Not the 422 at the ninth level of replies. |
| `POST /lists/{list_id}/items` | Not the 409 past 2000 titles in one list. |
| `POST /auth/register` | Not the human check (400 and 503): it is switched off on the contract server. |
| `POST /auth/login/code` | Not the 401 of a challenge older than ten minutes: the server's clock can't be moved. |
| `every route` | Not the 503s and the 422 the server gives for database trouble (a time limit, a lost connection, a value Postgres refuses beyond the id case in library/save-and-list), nor the 413 for a body over 20 MB. |

## Calls outside the description

The admin panel, the pages and the bait paths are not in the OpenAPI description.

| Route | Cases |
|---|---|
| `DELETE /health` | 1: server/basics/wrong-method |
| `GET /.env` | 1: guarded:limits/bait/bait-from-another-sites-page |
| `GET /admin` | 5: admin/sign-in/panel-with-no-admin-yet, admin/sign-in/panel-no-session, admin/sign-in/panel-before-the-code, admin/sign-in/panel, admin/sign-in/panel-after-sign-out |
| `GET /admin/` | 1: admin/pages/dashboard |
| `GET /admin/app-releases` | 1: admin/pages/app-releases |
| `GET /admin/bans` | 1: admin/pages/bans |
| `GET /admin/comments` | 3: admin/pages/comments, moderation/reported-content/comments-page, moderation/reported-content/comments-page-of-one-account |
| `GET /admin/decisions` | 3: admin/pages/decisions, moderation/reported-content/decisions-page, moderation/account-measures/decisions-page |
| `GET /admin/devices` | 1: admin/pages/devices |
| `GET /admin/invites` | 1: admin/pages/invites |
| `GET /admin/legal-notices` | 1: admin/pages/legal-notices |
| `GET /admin/login` | 2: admin/sign-in/login-page, admin/sign-in/login-page-when-signed-in |
| `GET /admin/login/code` | 1: admin/sign-in/code-page |
| `GET /admin/no-such-page` | 1: admin/pages/no-such-page |
| `GET /admin/periodic-tasks` | 1: admin/pages/periodic-tasks |
| `GET /admin/premium` | 1: admin/pages/premium |
| `GET /admin/reported-reviews` | 2: admin/pages/reported-reviews, moderation/reported-content/reported-reviews-page |
| `GET /admin/reported-users` | 2: admin/pages/reported-users, moderation/reported-content/reported-users-page |
| `GET /admin/security` | 1: admin/pages/security |
| `GET /admin/settings` | 2: admin/pages/settings, moderation/reported-content/moderator-may-not-open-settings |
| `GET /admin/usage` | 1: admin/pages/usage |
| `GET /admin/usage/endpoint` | 1: admin/pages/usage-of-one-route |
| `GET /admin/users` | 3: admin/sign-in/page-no-session-keeps-the-way-back, admin/pages/users, admin/pages/users-search |
| `GET /admin/users/999999` | 1: admin/pages/user-missing |
| `GET /admin/users/{id}` | 2: admin/pages/user, moderation/account-measures/account-page-while-suspended |
| `GET /admin/users/{id}/endpoints` | 1: admin/pages/user-endpoints |
| `GET /admin/users/{id}/library` | 1: admin/pages/user-library |
| `GET /auth/account-deletion` | 1: accounts/delete-account/web-page |
| `GET /auth/turnstile-widget/no-such-session` | 1: accounts/human-check-off/widget-unknown-session |
| `GET /breren-logo.svg` | 1: server/basics/publisher-logo |
| `GET /docs` | 1: server/basics/docs-are-off |
| `GET /favicon.ico` | 1: server/basics/favicon |
| `GET /no/such/path` | 2: server/basics/unknown-path, guarded:limits/probing/third-unknown-path |
| `GET /openapi.json` | 1: server/basics/api-description-is-off |
| `GET /robots.txt` | 1: guarded:limits/bait/robots |
| `GET /wp-login.php` | 1: guarded:limits/bait/bait |
| `GET {id}` | 1: accounts/profile/avatar-file |
| `OPTIONS /media` | 2: server/basics/preflight-from-the-web-app, server/basics/preflight-from-another-site |
| `POST /admin/app-releases` | 9: server/app-releases/upload, server/app-releases/upload-same-again, server/app-releases/upload-unsigned-for-another-phone, server/app-releases/upload-bad-version, server/app-releases/upload-unknown-platform, server/app-releases/upload-no-file, server/app-releases/upload-wrong-token, server/app-releases/upload-no-token-and-no-admin, server/app-releases/upload-no-token |
| `POST /admin/app-releases/{id}/delete` | 1: server/app-releases/delete-with-the-token |
| `POST /admin/bans/999999/delete` | 1: admin/actions/ban-of-an-address-missing |
| `POST /admin/comments/999999/delete` | 1: moderation/reported-content/remove-comment-missing |
| `POST /admin/comments/999999/dismiss-reports` | 1: moderation/reported-content/dismiss-comment-reports-missing |
| `POST /admin/comments/{id}/delete` | 5: moderation/reported-content/remove-comment-without-a-reason, moderation/reported-content/remove-comment-unknown-reason, moderation/reported-content/remove-comment, moderation/reported-content/remove-comment-again, moderation/reported-content/remove-comment-no-session |
| `POST /admin/comments/{id}/dismiss-reports` | 1: moderation/reported-content/dismiss-comment-reports |
| `POST /admin/decisions/1/resend` | 1: moderation/reported-content/resend-decision-mail |
| `POST /admin/decisions/999999/resend` | 1: moderation/reported-content/resend-decision-mail-missing |
| `POST /admin/invites/1/delete` | 1: admin/actions/invite-delete |
| `POST /admin/invites/1/reset-uses` | 1: admin/actions/invite-reset-uses |
| `POST /admin/invites/1/restore` | 1: admin/actions/invite-restore |
| `POST /admin/invites/1/restore-expiry` | 1: admin/actions/invite-restore-expiry |
| `POST /admin/invites/1/revoke` | 1: admin/actions/invite-revoke |
| `POST /admin/invites/999999/delete` | 1: admin/actions/invite-delete-missing |
| `POST /admin/invites/create` | 5: admin/sign-in/action-no-session, admin/sign-in/action-from-another-site, admin/actions/invite-create, admin/actions/invite-create-bad-uses, admin/actions/invite-create-bad-date |
| `POST /admin/legal-notices/send` | 1: admin/actions/legal-notice-not-confirmed |
| `POST /admin/login` | 3: admin/sign-in/wrong-password, admin/sign-in/account-without-a-role, admin/sign-in/password-step |
| `POST /admin/login/code` | 2: admin/sign-in/wrong-code, admin/sign-in/code-step |
| `POST /admin/logout` | 1: admin/sign-in/sign-out |
| `POST /admin/periodic-tasks/interval` | 2: admin/actions/task-interval, admin/actions/task-interval-zero |
| `POST /admin/periodic-tasks/toggle` | 2: admin/actions/task-off, admin/actions/task-unknown |
| `POST /admin/premium/toggle` | 2: admin/actions/perk-off, admin/actions/perk-unknown |
| `POST /admin/reported-reviews/999999/delete` | 1: moderation/reported-content/remove-review-missing |
| `POST /admin/reported-reviews/{id}/delete` | 2: moderation/reported-content/remove-review-without-a-reason, moderation/reported-content/remove-review |
| `POST /admin/reported-reviews/{id}/dismiss` | 1: moderation/reported-content/dismiss-review-report |
| `POST /admin/reported-users/999999/dismiss` | 1: moderation/reported-content/dismiss-profile-report-missing |
| `POST /admin/reported-users/{id}/dismiss` | 1: moderation/reported-content/dismiss-profile-report |
| `POST /admin/security/recovery-codes` | 1: admin/actions/recovery-codes-wrong-code |
| `POST /admin/users/999999/ban` | 1: moderation/account-measures/suspend-missing |
| `POST /admin/users/999999/verify` | 1: admin/actions/action-on-missing-account |
| `POST /admin/users/{id}/ban` | 5: moderation/reported-content/moderator-may-suspend, moderation/account-measures/suspend-without-a-reason, moderation/account-measures/suspend, moderation/account-measures/suspend-twice, moderation/account-measures/suspend-the-last-admin |
| `POST /admin/users/{id}/cancel-deletion` | 1: admin/actions/cancel-deletion-nothing-pending |
| `POST /admin/users/{id}/delete` | 3: moderation/reported-content/moderator-may-not-close-an-account, moderation/account-measures/close-account-unknown-reason, moderation/account-measures/close-account |
| `POST /admin/users/{id}/edit` | 3: admin/actions/edit-name, admin/actions/edit-name-taken, admin/actions/edit-bad-address |
| `POST /admin/users/{id}/password` | 2: admin/actions/set-password, admin/actions/set-password-too-short |
| `POST /admin/users/{id}/premium` | 2: admin/actions/grant-premium, admin/actions/grant-premium-zero-days |
| `POST /admin/users/{id}/premium/revoke` | 1: admin/actions/revoke-premium |
| `POST /admin/users/{id}/reset-login-limit` | 1: admin/actions/reset-login-limit |
| `POST /admin/users/{id}/reset-onboarding` | 1: admin/actions/reset-onboarding |
| `POST /admin/users/{id}/unban` | 1: moderation/account-measures/lift |
| `POST /admin/users/{id}/unverify` | 1: admin/actions/unverify |
| `POST /admin/users/{id}/unwhitelist-review` | 3: moderation/account-measures/withdraw-review-rights-unknown-reason, moderation/account-measures/withdraw-review-rights, moderation/account-measures/withdraw-review-rights-without-a-reason |
| `POST /admin/users/{id}/verify` | 1: admin/actions/verify |
| `POST /admin/users/{id}/verify/deny` | 1: admin/actions/deny-verification |
| `POST /admin/users/{id}/whitelist-review` | 1: moderation/account-measures/give-review-rights |
| `POST /auth/account-deletion` | 2: accounts/delete-account/web-page-wrong-password, accounts/delete-account/web-page-asked |
| `POST /auth/turnstile-callback/no-such-session` | 1: accounts/human-check-off/callback-unknown-session |

## Outside the description and not called

Hidden routes no case calls.

| Where | What is left out, and why |
|---|---|
| `/admin/update, /admin/update/status` | Not called: the update page asks the release feeds and runs git. |
| `/admin/enrol, /admin/devices/*, /admin/devices/pair|challenge|session` | Not called: setting an authenticator up in the panel reads the secret from the page, and pairing a phone needs its key pair. |
| `POST /admin/settings, POST /admin/legal-notices/send (confirmed)` | Not called with valid input: the settings form sends every setting at once, and a sent legal notice e-mails every account. |
| `GET /auth/turnstile-widget, POST /auth/turnstile-callback` | Only their 404s: the human check is off. |
