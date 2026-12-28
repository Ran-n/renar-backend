/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 02:51:48.463825
+ Revised: 	2026/12/28 05:19:21.372527
*/

-- What an address stands for, as network_of of renar-model-guard has it: an IPv6 one for its first 64 bits, an IPv4 one written
-- as an IPv6 one for itself, whatever interface it names, and a text that is no address for itself. A test compares the two.
CREATE FUNCTION address_network(p_address text) RETURNS text
    LANGUAGE plpgsql IMMUTABLE STRICT
    AS $$
DECLARE
    address inet;
BEGIN
    IF strpos(p_address, '/') > 0 THEN
        RETURN p_address;
    END IF;
    address := split_part(p_address, '%', 1)::inet;
    IF family(address) = 4 THEN
        RETURN host(address);
    ELSIF address << inet '::ffff:0:0/96' THEN
        RETURN host(inet '0.0.0.0' + (address - inet '::ffff:0:0'));
    END IF;
    RETURN host(network(set_masklen(address, 64)));
EXCEPTION WHEN invalid_text_representation THEN
    RETURN p_address;
END;
$$;

-- A ban keeps the address it was given for and holds for its network, which is now beside it, so that both are found by an
-- index. Older versions stored one for each address: the first of a network says all that the others do.
ALTER TABLE banned_ips ADD COLUMN network character varying(45) NOT NULL
    GENERATED ALWAYS AS (address_network(ip)) STORED;
DELETE FROM banned_ips USING banned_ips AS earlier
    WHERE earlier.network = banned_ips.network AND earlier.id < banned_ips.id;
CREATE UNIQUE INDEX ix_banned_ips_network ON banned_ips USING btree (network);

-- Offences are counted by network. Those that older versions counted by address are joined.
INSERT INTO strikes (ip, count, reason, banned_until, last_offense_at)
SELECT address_network(ip), max(count), (array_agg(reason ORDER BY last_offense_at DESC))[1], max(banned_until),
    max(last_offense_at)
FROM strikes WHERE ip <> address_network(ip) GROUP BY address_network(ip)
ON CONFLICT (ip) DO UPDATE SET count = greatest(strikes.count, excluded.count),
    banned_until = greatest(strikes.banned_until, excluded.banned_until),
    last_offense_at = greatest(strikes.last_offense_at, excluded.last_offense_at);
DELETE FROM strikes WHERE ip <> address_network(ip);

-- Where a code was mailed, as a hash of the address's key: whoever owns an address gets only so many a day, whichever accounts
-- ask for them. It goes with the code, a day after that expired.
ALTER TABLE email_confirmation_codes ADD COLUMN address_hash bytea;
CREATE INDEX ix_email_confirmation_codes_address_hash ON email_confirmation_codes USING btree (address_hash, created_at);
CREATE INDEX ix_email_confirmation_codes_created_at ON email_confirmation_codes USING btree (created_at);

-- Turning an authenticator on ends the sessions from before it, all but the one it was turned on with, which is told by the hash
-- of its token. They stay when the authenticator is turned off: a session that ended doesn't come back.
ALTER TABLE user_authenticators ADD COLUMN sessions_since timestamp with time zone, ADD COLUMN kept_session bytea;

-- What the panel counts: the sign-ups of each day, and the e-mails about the legal texts that are due.
-- One made beforehand that failed halfway is still there under its name, and answers nothing: it goes first.
DO $$
DECLARE
    broken name;
BEGIN
    FOR broken IN SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE NOT i.indisvalid AND n.nspname = current_schema()
            AND c.relname IN ('ix_users_created_at', 'ix_legal_notices_unmailed')
    LOOP
        EXECUTE format('DROP INDEX %I', broken);
    END LOOP;
END
$$;

CREATE INDEX IF NOT EXISTS ix_users_created_at ON users USING btree (created_at);
CREATE INDEX IF NOT EXISTS ix_legal_notices_unmailed ON legal_notices USING btree (document_date, user_id)
    WHERE emailed_at IS NULL;
