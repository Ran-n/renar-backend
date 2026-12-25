/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:48.918891
+ Revised: 	2026/12/25 14:35:48.918891
*/

INSERT INTO images (id, hash, size_bytes, created_at) VALUES (1, 'seeded-picture-1', 1, now());
INSERT INTO images (id, hash, size_bytes, created_at) VALUES (2, 'seeded-picture-2', 1, now());
INSERT INTO users (id, username, username_key, email, password_hash, created_at, email_confirmed) VALUES (1, 'seed_plain', 'seed_plain', 'seed_plain@example.com', '$2b$04$R1r0K8OU2/SHG2vCevdoTeIg4XgP0IeXybJscqL.suuU.2XPQOo6a', '2026-01-02 03:04:05+00', true);
INSERT INTO users (id, username, username_key, email, password_hash, created_at, email_confirmed, premium_until, pending_email, verified, tester_since, ring_color, home_season_color, status_colors, countdown_colors, language, theme, avatar_id, background_id) VALUES (2, 'seed_full', 'seed_full', 'seed_full@example.com', '$2b$04$3kcEdrpb7nVGcpfiG2ADIe3wtgEY4vzsyjZYOUDVC2TFDgGfGS7sS', '2026-02-03 04:05:06.5+00', true, '2999-01-01 00:00:00.123456+00', 'seed_next@example.com', true, '2026-01-02 03:04:05+00', '#E5484D', '#000000', '{"watching": "#112233", "dropped": "#445566", "a": "é"}', '{}', 'gl', 'nord', 1, 2);
INSERT INTO users (id, username, username_key, email, password_hash, created_at, email_confirmed) VALUES (3, 'seed_long', 'seed_long', 'seed_long@example.com', '$2b$12$FzdFSZIupO.Pzozi.z3ku.PPxib4cOrpMRj6KCLlPI.mGRci2h4/.', '2026-01-02 03:04:05+00', true);
INSERT INTO users (id, username, username_key, email, password_hash, created_at, email_confirmed, banned) VALUES (4, 'seed_banned', 'seed_banned', 'seed_banned@example.com', '$2b$04$CyIi.zjne9vZscX4Qypei.Ecn3kCCiMQ6eqbm01dAzekK5Qlyfxve', '2026-01-02 03:04:05+00', true, true);
INSERT INTO users (id, username, username_key, email, password_hash, created_at) VALUES (5, 'seed_fresh', 'seed_fresh', 'seed_fresh@example.com', '$2b$04$BVLomOj4eLjuc/YNagTYLeTmbOWyGLv1hYG7dFPOVrCI7vud7LKjq', now() - interval '2 days 1 hour');
INSERT INTO users (id, username, username_key, email, password_hash, created_at) VALUES (6, 'seed_late', 'seed_late', 'seed_late@example.com', '$2b$04$HtK6Xg9z12SlUJfjbdynxeYW8tqYUPN1IHy0PWm.oCqw8JrHiX7t.', now() - interval '7 days 1 hour');
INSERT INTO users (id, username, username_key, email, password_hash, created_at, email_confirmed, deletion_requested_at) VALUES (7, 'seed_leaving', 'seed_leaving', 'seed_leaving@example.com', '$2b$04$CHXPwCaJBvKsTNvv0mNjWu76JvxdFvb379lLCtVsXPzC1drIOyS4K', '2026-01-02 03:04:05+00', true, now() - interval '1 day');
INSERT INTO users (id, username, username_key, email, password_hash, created_at, email_confirmed) VALUES (8, 'seed_gone', 'seed_gone', 'seed_gone@example.com', '$2b$04$vR1GobIk0.snbtVdeD742u35KaPeqeVYSM7T48ImosUYL27EMIAaW', '2026-01-02 03:04:05+00', true);
INSERT INTO users (id, username, username_key, email, password_hash, created_at, email_confirmed) VALUES (9, 'seed_code', 'seed_code', 'seed_code@example.com', '$2b$04$6.K6Xm77GuWqLZQKS1A1C.5dy7y6edTUdBZ2FiLxyXkvMD2bNqIMe', '2026-01-02 03:04:05+00', true);
INSERT INTO users (id, username, username_key, email, password_hash, created_at, email_confirmed) VALUES (10, 'seed_role', 'seed_role', 'seed_role@example.com', '$2b$04$GltcH2hQWQes9GS08g0kpe4B9d7TXCnnOPv502tCejJ3TNA5t62DK', '2026-01-02 03:04:05+00', true);
INSERT INTO users (id, username, username_key, email, password_hash, created_at, email_confirmed) VALUES (11, 'seed_broken', 'seed_broken', 'seed_broken@example.com', 'not a hash', '2026-01-02 03:04:05+00', true);
INSERT INTO user_authenticators (user_id, secret_enc, version) VALUES (9, '\xa4e3a6b23b52f9a8275368db6966e3b1e34fe053e0ef770cb1a1f0fcbf9e72450cc5ad08563a40b03026a58e846c7cccba94a1d9e9b6c24ed1257860', 3);
INSERT INTO authenticator_recovery_codes (user_id, code_hash) VALUES (9, '5b2d2ff55b810f230a98633d34de846c2f26ce5cc0387c6e6bf58e1835a1771f');
INSERT INTO authenticator_recovery_codes (user_id, code_hash) VALUES (9, 'c38be1d528b344a85ee762bc262b529f73b1ee6ec11a32c6b02447893a2e4627');
INSERT INTO authenticator_recovery_codes (user_id, code_hash) VALUES (9, 'a401980ec1e00694ffbe533b2a51d8b39a833939e73f4416fa9414197644ea09');
INSERT INTO admin_accounts (user_id, role, granted_at) VALUES (10, 'moderator', now());
INSERT INTO review_whitelist (user_id, created_at) VALUES (2, now());
SELECT setval('users_id_seq', 100);
