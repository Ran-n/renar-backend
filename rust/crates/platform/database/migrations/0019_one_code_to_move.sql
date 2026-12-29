/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 09:20:36.450484
+ Revised: 	2026/12/29 09:20:36.450484
*/

-- Moving to another address takes the password and one code, mailed to the new address. A move begun before that never
-- asked for the password, so it is called off: its owner asks again.
UPDATE email_confirmation_codes SET consumed_at = now()
    WHERE purpose IN ('change_authorize', 'change_confirm') AND consumed_at IS NULL;
UPDATE users SET pending_email = NULL WHERE pending_email IS NOT NULL;
