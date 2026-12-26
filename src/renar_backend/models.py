#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:14.419974
Revised: 2026/12/26 18:39:45.412561
"""

# File-size reason: one domain per model; splitting by domain is tracked as B28.

import enum
from collections.abc import Iterable
from datetime import UTC, date, datetime
from typing import TYPE_CHECKING

from sqlalchemy import (
    DDL,
    BigInteger,
    Boolean,
    CheckConstraint,
    Column,
    Date,
    DateTime,
    Enum,
    ForeignKey,
    Index,
    Integer,
    LargeBinary,
    SmallInteger,
    String,
    Table,
    Text,
    UniqueConstraint,
    column,
    event,
    select,
)
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.orm import Mapped, Session, mapped_column, object_session, relationship, validates

from .database import Base
from .db_triggers import (
    RATING_AGGREGATES_TRIGGER_SQL,
    STATUS_HISTORY_TRIGGER_SQL,
    USER_COUNT_TRIGGER_SQL,
    WATCH_CORRECTIONS_TRIGGER_SQL,
    WATCH_MINUTES_TRIGGER_SQL,
)
from .image_urls import BACKDROP_SIZE, artwork_id_of_source, title_image_url
from .users.username_key import username_key

if TYPE_CHECKING:
    from .catalog.progress import EpisodeCounts


def utcnow() -> datetime:
    return datetime.now(UTC)


def utc_today() -> date:
    """Today in UTC, the day every date comparison uses (air and release
    dates): never the host's local date, which depends on where it runs."""
    return utcnow().date()


def normalize_title_key(title: str) -> str:
    """Fallback identity for a title with no tmdb_id: used by both Title.title_key
    and Comment.title_key so a manually-entered title and its comment thread
    always agree on which "global" title they belong to.
    """
    return title.strip().casefold()


class MediaType(enum.StrEnum):
    film = "film"
    tv_show = "tv_show"
    book = "book"


class WatchStatus(enum.StrEnum):
    want_to_watch = "want_to_watch"
    watching = "watching"
    paused = "paused"
    completed = "completed"
    dropped = "dropped"


class PersonRole(enum.StrEnum):
    """What a person did for a title (item 65): acted in it, directed a film,
    or created a show."""

    cast = "cast"
    director = "director"
    creator = "creator"


class AdaptationMatch(enum.StrEnum):
    """How a film or series is based on a book, said from the book's side
    (item 75): on this very book, on a part of it, or on the whole it is part of."""

    direct = "direct"
    part = "part"
    whole = "whole"


class EditionSource(enum.StrEnum):
    """How a library entry's edition was chosen (item 76): guessed by the app
    language, picked by the reader, or named by a scanned or typed ISBN."""

    guess = "guess"
    picked = "picked"
    isbn = "isbn"


class WatchScreen(enum.StrEnum):
    """What a watch was seen on (item 66), apart from the platform it came from
    (StreamingProvider). A fixed list, so it can be counted."""

    tv = "tv"
    computer = "computer"
    tablet = "tablet"
    phone = "phone"
    cinema = "cinema"


class DateOrigin(enum.StrEnum):
    """How a watch's date came about (item 61). NULL on a row means "recorded
    before this was kept", which is unknown, not any of these."""

    marked = "marked"  # one episode or film, tapped
    bulk = "bulk"  # more than one episode in one request, or a show set to completed
    edited = "edited"  # given or changed by the user (item 60)
    imported = "imported"  # taken from an import file
    assumed = "assumed"  # an import with no date: stamped with the import's time


# The four countdown-pill tiers on the Upcoming screen (see routers/upcoming.py
# and the frontend's upcoming_view._countdown): today/tomorrow, this week,
# further out (weeks/months), and past. Each is independently color-
# customizable — see User.countdown_colors below.
COUNTDOWN_TIERS: tuple[str, ...] = ("urgent", "soon", "later", "past")


class Image(Base):
    """Content-addressed stored file: one row per unique blake3 hash.

    The actual bytes live on disk as <images_dir>/<hash>.jpg; multiple users
    with the same picture share one row and one file.
    """

    __tablename__ = "images"

    id: Mapped[int] = mapped_column(primary_key=True)
    hash: Mapped[str] = mapped_column(String(64), unique=True, index=True)
    size_bytes: Mapped[int] = mapped_column(Integer, default=0)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    # The TMDB alternate URL this was downloaded from, when it was set that
    # way rather than uploaded — lets the frontend's alternates picker mark
    # which tile is the current pick without re-deriving/guessing an image
    # identity. Null for uploads (no source URL to record) and for images
    # created before this column existed.
    source_url: Mapped[str | None] = mapped_column(String(500), nullable=True)


class BannedIP(Base):
    """Permanently banned client IP, persisted so bans survive restarts.

    Earned either instantly (honeypot hits) or by accumulating enough
    strikes (see Strike below). Rows are removable from the admin panel
    (/admin/bans).
    """

    __tablename__ = "banned_ips"

    id: Mapped[int] = mapped_column(primary_key=True)
    ip: Mapped[str] = mapped_column(String(45), unique=True, index=True)  # 45 chars fits IPv6
    reason: Mapped[str] = mapped_column(String(255), default="")
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class Strike(Base):
    """Persisted repeat-offender counter, one row per offending IP.

    Backs temporary bans (rate-limit floods, route probing) so the
    escalating ban duration and offense count survive a restart instead of
    resetting — one row per IP, not one row per offense, so this can never
    grow unbounded. Once `count` reaches settings.strike_ban_threshold the
    IP is promoted to a permanent ban (BannedIP).
    """

    __tablename__ = "strikes"

    id: Mapped[int] = mapped_column(primary_key=True)
    ip: Mapped[str] = mapped_column(String(45), unique=True, index=True)
    count: Mapped[int] = mapped_column(Integer, default=1)
    reason: Mapped[str] = mapped_column(String(255), default="")
    banned_until: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    last_offense_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class TurnstileWidgetSession(Base):
    """One row per register-screen Turnstile widget session, persisted so a
    session created just before a backend restart doesn't 404 when its
    callback/poll lands on the fresh process (see users/turnstile.py).

    `id` is the session_id itself (secrets.token_urlsafe(24)) — unguessable
    and unique on its own, so no separate surrogate key is worth carrying.
    Expired rows (see users/turnstile.py's TTL) are swept opportunistically
    on creation of a new session, not by a scheduled job — traffic to this
    endpoint is register-screen-only, never high enough to need one.
    """

    __tablename__ = "turnstile_widget_sessions"

    id: Mapped[str] = mapped_column(String(64), primary_key=True)
    token: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class User(Base):
    __tablename__ = "users"
    # Composite, not a plain index on total_watch_minutes: the rank query
    # (routers/stats.py _compute_ranking) breaks ties on created_at, and
    # this is the index the migration built (a7c2e9f4b816).
    # The e-mail checks: an address is stored only lower-cased and trimmed
    # (credentials.normalize_email), so the unique index means "the same
    # address" and sign-in finds it however it is typed (migration 95aea857ab64).
    __table_args__ = (
        Index("ix_users_total_watch_minutes", "total_watch_minutes", "created_at"),
        CheckConstraint("email = lower(btrim(email))", name="ck_users_email_normalized"),
        CheckConstraint(
            "pending_email IS NULL OR pending_email = lower(btrim(pending_email))",
            name="ck_users_pending_email_normalized",
        ),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    username: Mapped[str] = mapped_column(String(50), unique=True, index=True)
    # What makes two names "the same name" (users/username_key.py): case,
    # surrounding spaces and look-alike letters folded. Unique, so `bob` can't
    # sit next to `Bob`; set from `username` by _derive_username_key, never by
    # hand. Unbounded: a prototype can be longer than its letter (m -> rn).
    username_key: Mapped[str] = mapped_column(String, unique=True, index=True)
    email: Mapped[str] = mapped_column(String(255), unique=True, index=True)
    password_hash: Mapped[str] = mapped_column(String(255))
    # Bumped whenever the password changes (self-service or admin reset).
    # get_current_user rejects any bearer token issued before this moment, so
    # a leaked token stops working as soon as the password it was minted
    # under is replaced, instead of staying valid for the rest of its
    # ACCESS_TOKEN_EXPIRE_MINUTES lifetime. NULL means "never changed since
    # this column existed" — no cutoff to enforce.
    password_changed_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # When the user ticked the sign-up box accepting the Terms of Service and
    # the Privacy Policy and confirming they're 14 or older (the record of
    # consent). NULL for accounts created before the box existed.
    terms_accepted_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # True once the user has completed a code-confirmation round trip proving
    # ownership of `email` (see users/email_confirmation.py). Indexed: it's
    # filtered on every /stats/ranking request (routers/stats.py._compute_ranking)
    # to keep unconfirmed/throwaway accounts out of the leaderboard. Backfilled
    # to True for every pre-existing account by migration (see its docstring
    # for why: an account-age-based grace period would otherwise lock out an
    # established user base on day one).
    email_confirmed: Mapped[bool] = mapped_column(Boolean, default=False, server_default="false", index=True)
    # True when email_confirmed was set to True without the user ever
    # completing the code round trip: either they registered while
    # SiteSettings.email_confirmation_enabled was off (routers/auth.py's
    # register), or an admin disabled that toggle while this account was
    # still unconfirmed (routers/admin/settings.py's bulk-confirm). Purely
    # informational — nothing re-gates on it — so an admin auditing the user
    # list can tell "confirmed via the real flow" from "confirmed because
    # the requirement was off at the time."
    email_confirmation_bypassed: Mapped[bool] = mapped_column(Boolean, default=False, server_default="false")
    # Set while an email-change is awaiting its two-step confirmation
    # (see routers/auth.py's update_profile) — `email` itself only ever
    # changes once the new address's own code is confirmed.
    pending_email: Mapped[str | None] = mapped_column(String(255), nullable=True)
    language: Mapped[str] = mapped_column(String(10), default="en")
    # When set, library tiles show Title.original_title instead of the
    # localized display_title (see list_media's `lang` param).
    show_original_titles: Mapped[bool] = mapped_column(Boolean, default=False, server_default="false")
    avatar_id: Mapped[int | None] = mapped_column(ForeignKey("images.id"), nullable=True, index=True)
    background_id: Mapped[int | None] = mapped_column(ForeignKey("images.id"), nullable=True, index=True)
    banned: Mapped[bool] = mapped_column(Boolean, default=False, index=True)
    ban_reason: Mapped[str | None] = mapped_column(String(255), nullable=True)
    # Set by a self-service DELETE /auth/me (or the admin's soft-delete
    # action) to start the grace period instead of purging immediately; NULL
    # means no deletion is pending. Logging back in auto-cancels it (see
    # routers/auth.py's login). The account_purge periodic task
    # (task_runs.py) permanently deletes rows older than
    # SiteSettings.deletion_grace_days via users/accounts.py's delete_account
    # — the same final-purge path an admin hard-delete uses directly.
    deletion_requested_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True, index=True)
    # Premium is a timestamp, not a bool: active while utcnow() < premium_until,
    # so lapsing, renewals and admin-granted trial time are all one field.
    premium_until: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # Admin-granted; the displayed badge is derived (verified wins over premium)
    # and disappears while premium is lapsed — the stored flags stay put.
    verified: Mapped[bool] = mapped_column(Boolean, default=False)
    verification_requested: Mapped[bool] = mapped_column(Boolean, default=False)
    # When the account got the closed-test tester perks (users/testers.py); NULL
    # for everyone else. Its mark doesn't depend on premium_until.
    tester_since: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # Any hex color (validated server-side against hex format, not restricted
    # to premium.PALETTE — that's just the suggested-swatch list GET
    # /premium/palette returns); kept when premium lapses but only served/
    # applied while premium is active.
    ring_color: Mapped[str | None] = mapped_column(String(7), nullable=True)
    name_color: Mapped[str | None] = mapped_column(String(7), nullable=True)
    # Chosen from premium.THEME_NAMES (validated server-side); kept when
    # premium lapses but reverts to the free theme on next apply.
    theme: Mapped[str] = mapped_column(String(20), default="gruvbox", server_default="gruvbox")
    # Home screen preferences. Independent of each other: hero_enabled controls
    # whether Home shows the featured "continue watching" card at all (off
    # falls back to a plain in-progress list); on_launch controls whether the
    # app opens on Home or Library. Synced server-side (like theme) so the
    # choice follows the account across devices, not just one client.
    home_hero_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    home_on_launch: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    # Home screen progress indicator. "rings" is the only free style (same
    # premium gate as theme, enforced in the /auth/profile route); season/
    # series colors are premium-only regardless of style, any hex color
    # (see ring_color above), kept when premium lapses but only applied
    # while active.
    home_progress_style: Mapped[str] = mapped_column(String(20), default="rings", server_default="rings")
    home_season_color: Mapped[str | None] = mapped_column(String(7), nullable=True)
    home_series_color: Mapped[str | None] = mapped_column(String(7), nullable=True)
    # Per-tier countdown-pill colors on the Upcoming screen — premium-only,
    # keyed by COUNTDOWN_TIERS ("urgent", "soon", "later", "past"), colors are
    # arbitrary hex (validated server-side, not restricted to premium.PALETTE
    # — see schemas.PremiumStyleUpdate). Missing keys fall back to the
    # theme's default color for that tier. Kept when premium lapses but only
    # applied while active, same as the two colors above.
    countdown_colors: Mapped[dict[str, str] | None] = mapped_column(JSONB, nullable=True)
    # Per-status accent overrides for Library cards (badge bar / progress
    # color) — premium-only, keyed by WatchStatus value, any hex color
    # (validated server-side, see ring_color above). Missing keys fall back
    # to the theme's default accent for that status. Kept when premium
    # lapses but only applied while active, same as the home season/series
    # colors.
    status_colors: Mapped[dict[str, str] | None] = mapped_column(JSONB, nullable=True)
    # Season/episode label format shown next to episode titles (Upcoming,
    # Title, Episode). "cross" ("1×05") is the only free style, same premium
    # gate as theme/progress style, enforced in the /auth/profile route.
    episode_label_style: Mapped[str] = mapped_column(String(20), default="cross", server_default="cross")
    # Set once the first-login welcome tour has been shown (or skipped).
    # Synced server-side so it doesn't re-appear on a different device.
    has_seen_welcome: Mapped[bool] = mapped_column(Boolean, default=False, server_default="false")
    # Ranking metrics (see routers/stats.py RANKING_METRICS): kept up to date
    # incrementally at write time (each write recomputes just the acting
    # user's own value — never a full-table scan), so leaderboard rank/total
    # can be read with a plain indexed COUNT query instead of aggregating
    # every user's library on every request.
    # BigInteger: a sum over a whole library can pass the INTEGER range (2**31 minutes)
    total_watch_minutes: Mapped[int] = mapped_column(BigInteger, default=0, server_default="0")
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    # The only usage fact stored here: everything else the admin panel shows
    # (login count, last login, request totals) is derived from login_events /
    # request_days / endpoint_stats. last_active_at has no other timestamped
    # record at full precision (request_days is per-day), so it lives here.
    last_active_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)

    avatar_image: Mapped[Image | None] = relationship(foreign_keys=[avatar_id])
    background_image: Mapped[Image | None] = relationship(foreign_keys=[background_id])
    library_entries: Mapped[list[LibraryEntry]] = relationship(back_populates="owner", cascade="all, delete-orphan")

    @validates("username")
    def _derive_username_key(self, _field: str, value: str) -> str:
        self.username_key = username_key(value)
        return value

    @property
    def avatar(self) -> str | None:
        """URL path the frontend can fetch, e.g. /images/<hash>."""
        return f"/images/{self.avatar_image.hash}" if self.avatar_image else None

    @property
    def background(self) -> str | None:
        """URL path for the profile background banner, e.g. /images/<hash>."""
        return f"/images/{self.background_image.hash}" if self.background_image else None

    @property
    def is_premium(self) -> bool:
        return self.premium_until is not None and self.premium_until > utcnow()

    @property
    def is_tester(self) -> bool:
        return self.tester_since is not None

    @property
    def authenticator_enabled(self) -> bool:
        """Whether signing in needs an authenticator code (users/authenticator.py).
        Read from the database each time, never from a cached relationship, so
        it follows a set-up or a reset made earlier in the same session."""
        session = object_session(self)
        if session is None or self.id is None:
            return False
        stmt = select(UserAuthenticator.user_id).where(
            UserAuthenticator.user_id == self.id, UserAuthenticator.secret_enc.is_not(None)
        )
        return session.scalar(stmt) is not None

    @property
    def badge(self) -> str | None:
        """The single badge shown next to the username: verified replaces
        premium (never both), and no badge at all once premium lapses."""
        if not self.is_premium:
            return None
        return "verified" if self.verified else "premium"


class AppCounters(Base):
    """Singleton row (id is always 1) holding site-wide counters too cheap to
    justify their own table, but too expensive to recompute with COUNT(*) on
    every read at scale — COUNT(*) has no O(1) shortcut in Postgres's MVCC
    even with an index, since visibility must be checked per row. Maintained
    by a trigger on the counted table (see db_triggers.py), same pattern as
    users.total_watch_minutes: the database keeps it correct atomically,
    nothing in application code has to remember to update it.

    total_users specifically backs /stats/ranking's percentile denominator —
    see routers/stats.py._compute_ranking and docs/design-decisions.md."""

    __tablename__ = "app_counters"
    __table_args__ = (CheckConstraint("id = 1", name="ck_app_counters_singleton"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    total_users: Mapped[int] = mapped_column(Integer, default=0, server_default="0")


class SiteSettings(Base):
    """Singleton row (id is always 1) holding admin-tunable runtime settings.

    Anti-abuse limits and registration flags live here so they can be changed
    from the admin panel without a server restart or an `.env` edit. Values
    are seeded from config.py defaults on the first read (upsert-on-read in
    site_settings.get_site_settings), then owned by the database.
    """

    __tablename__ = "site_settings"
    __table_args__ = (CheckConstraint("id = 1", name="ck_site_settings_singleton"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    invite_only: Mapped[bool] = mapped_column(Boolean, default=False, server_default="false")
    registration_open: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    # On/off switch for the Cloudflare Turnstile check on /auth/register,
    # independent of whether PROD_TURNSTILE_*/DEV_TURNSTILE_* are set in
    # .env (see config.py) — lets an admin fall back to IP rate-limiting
    # only without touching those credentials.
    turnstile_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    # Hostnames (exact match against the request's Host header, no scheme/
    # port) that get DEV_TURNSTILE_SITE_KEY/DEV_TURNSTILE_SECRET_KEY instead
    # of the PROD_TURNSTILE_* pair — see config.py's turnstile_site_key_for/
    # turnstile_secret_key_for, called with this list from routers/auth.py.
    # Empty means every request gets the prod pair.
    turnstile_dev_hostnames: Mapped[list[str]] = mapped_column(JSONB, default=list)
    # On/off switch for the registration/email-change confirmation-code flow
    # (see users/email_confirmation.py, routers/auth.py's register/login).
    # Off: new accounts are marked email_confirmed on creation instead of
    # having to verify, and login is never gated on it. Flipping this off
    # also bulk-confirms every currently-unconfirmed user (see
    # routers/admin/settings.py's save_settings) — "off" means the concept
    # stops mattering at all, not that existing unconfirmed accounts stay
    # silently excluded from /stats/ranking or blocked at login forever.
    email_confirmation_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    # Per-feature kill switches for premium perks — each independently
    # disables one perk for every user regardless of premium_until, without
    # touching the others. Existing subscriptions are preserved on the user
    # row either way; a feature switched back on immediately honors them
    # again. See users/premium.py::feature_enabled for the lookup and
    # PremiumFeature for the fixed set of valid names. Custom poster/backdrop
    # overrides are unaffected (still gated on is_premium alone) since
    # they're a display concern, not a subsystem entry point.
    premium_style_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    premium_verification_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    premium_background_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    premium_themes_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    premium_progress_style_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    premium_episode_label_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    premium_ranking_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    premium_badge_progress_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    premium_badge_showcase_enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    auth_rate_limit_per_minute: Mapped[int] = mapped_column(Integer, default=30)
    register_per_hour_per_ip: Mapped[int] = mapped_column(Integer, default=20)
    # GET /auth/username-available per IP and minute, apart from the auth budget.
    username_check_per_minute: Mapped[int] = mapped_column(Integer, default=60, server_default="60")
    rate_limit_per_minute: Mapped[int] = mapped_column(Integer, default=600)
    flood_ban_per_minute: Mapped[int] = mapped_column(Integer, default=2000)
    login_backoff_threshold: Mapped[int] = mapped_column(Integer, default=5)
    login_backoff_account_threshold: Mapped[int] = mapped_column(Integer, default=30)
    login_backoff_minutes: Mapped[int] = mapped_column(Integer, default=15)
    probe_ban_threshold: Mapped[int] = mapped_column(Integer, default=12)
    probe_window_minutes: Mapped[int] = mapped_column(Integer, default=10)
    ban_minutes: Mapped[int] = mapped_column(Integer, default=60)
    strike_ban_threshold: Mapped[int] = mapped_column(Integer, default=5)
    # False unless there's an actual reverse proxy/CDN in front of the app —
    # see client_ip() in users/security.py for why trusting X-Forwarded-For
    # without one lets any client spoof its IP.
    trust_proxy_headers: Mapped[bool] = mapped_column(Boolean, default=False, server_default="false")
    # IPs that skip the guard entirely (monitoring, local tooling).
    exempt_ips: Mapped[list[str]] = mapped_column(JSONB, default=list)
    # Persisted TMDB copies (tmdb_cache table) younger than this are served
    # without contacting TMDB; older ones refresh on access and are served
    # stale only while TMDB is unreachable (see tmdb/tmdb_store.py::_is_fresh).
    tmdb_db_cache_hours: Mapped[int] = mapped_column(Integer, default=24)
    # Transactional email (see users/email_confirmation.py) — seeded from
    # config.py's BREVO_API_KEY-adjacent settings, then owned live here.
    email_sender_address: Mapped[str] = mapped_column(String, default="noreply@renar.app")
    email_sender_name: Mapped[str] = mapped_column(String, default="Renar")
    confirmation_code_ttl_minutes: Mapped[int] = mapped_column(Integer, default=15)
    email_confirmation_grace_days: Mapped[int] = mapped_column(Integer, default=7)
    unconfirmed_account_cleanup_days: Mapped[int] = mapped_column(Integer, default=14)
    # How long a released username (see ReleasedUsername below) stays blocked
    # from re-registration after its account is deleted — stops an abandoned
    # or abusive account's username from being immediately re-squatted by
    # someone else the moment it frees up.
    username_cooldown_days: Mapped[int] = mapped_column(Integer, default=30, server_default="30")
    # Days before a self-requested account deletion is actually purged (see
    # users/accounts.py's request_deletion/cancel_deletion and the
    # account_purge periodic task) — logging back in during the window
    # auto-cancels the pending deletion.
    deletion_grace_days: Mapped[int] = mapped_column(Integer, default=30, server_default="30")


class PeriodicTaskRun(Base):
    """One row per background task key (see task_runs.TASKS): whether it's
    enabled, its admin-configurable poll interval, and its last-run outcome.

    Replaces the old grouped SiteSettings booleans (episode_check_enabled,
    film_check_enabled, bans_check_enabled) and the single shared
    EPISODE_CHECK_MINUTES env var — each task is now independently
    controllable. A missing row (task never toggled/run) is treated as
    enabled with the task's coded default interval; see task_runs.py.
    """

    __tablename__ = "periodic_task_runs"

    task_key: Mapped[str] = mapped_column(String, primary_key=True)
    enabled: Mapped[bool] = mapped_column(Boolean, default=True, server_default="true")
    interval_minutes: Mapped[int | None] = mapped_column(Integer, nullable=True)
    last_started_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    last_finished_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    last_status: Mapped[str | None] = mapped_column(String, nullable=True)
    last_detail: Mapped[str] = mapped_column(Text, default="", server_default="")


class AppRelease(Base):
    """One uploaded Android APK served to in-app updates (see app_releases.py).

    BCNF: the candidate keys are ``id``, ``(platform, version)``, ``blake3``
    and ``sha256``; every other column depends only on them. The file's path
    is derived from ``blake3`` at runtime, never stored, and there is no
    version-sort column because it would be derived from ``version``.
    """

    __tablename__ = "app_releases"
    __table_args__ = (UniqueConstraint("platform", "version", name="uq_app_releases_platform_version"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    platform: Mapped[str] = mapped_column(String, nullable=False)
    version: Mapped[str] = mapped_column(String, nullable=False)
    blake3: Mapped[str] = mapped_column(String(64), unique=True, nullable=False)
    sha256: Mapped[str] = mapped_column(String(64), unique=True, nullable=False)
    size_bytes: Mapped[int] = mapped_column(BigInteger, nullable=False)
    # Free-text release notes (exposed as ``notes`` in the API); singular
    # name because it is one blob, not a list of values.
    changelog: Mapped[str | None] = mapped_column(Text, nullable=True)
    # The release statement renar-frontend's publish step signs (minisign format,
    # at most 2048 characters). Null for uploads made before it was kept, and for
    # uploads that sent none: the app refuses to install an unsigned release.
    signature: Mapped[str | None] = mapped_column(String(2048), nullable=True)
    uploaded_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class InviteCode(Base):
    """Admin-generated registration token for invite-only mode.

    A code is valid when: not revoked, (max_uses is None or uses < max_uses),
    and (expires_at is None or expires_at > utcnow()). max_uses is None for
    an unlimited-use code (e.g. a public "join us" link).

    created_by_user_id is None when generated from the admin panel (the panel
    signs in with cookie sessions and AdminAccount roles, not a users.id row
    on this code); the field is here for future user-generated referral codes.
    In that case created_by_admin instead carries the admin's username.
    """

    __tablename__ = "invite_codes"

    id: Mapped[int] = mapped_column(primary_key=True)
    code: Mapped[str] = mapped_column(String(32), unique=True, index=True)
    created_by_user_id: Mapped[int | None] = mapped_column(ForeignKey("users.id"), nullable=True, index=True)
    created_by_admin: Mapped[str | None] = mapped_column(String(150), nullable=True)
    # No Python-side default: every caller (admin panel, tests) passes this
    # explicitly, and a default=1 here would silently override an explicit
    # None (unlimited) at flush time.
    max_uses: Mapped[int | None] = mapped_column(Integer, nullable=True)
    uses: Mapped[int] = mapped_column(Integer, default=0)
    expires_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    revoked: Mapped[bool] = mapped_column(Boolean, default=False)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    # Timestamp of the most recent redemption. Registration already refuses a
    # redemption once uses >= max_uses (routers/auth.py), so once a code is
    # exhausted this is exactly the moment it became exhausted — lets the
    # admin panel tell whether a code that's both past its expires_at and at
    # its use cap hit one before the other.
    last_used_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)

    created_by: Mapped[User | None] = relationship(foreign_keys=[created_by_user_id])


class AdminRole(enum.StrEnum):
    """What an admin account may do in the panel: ``admin`` everything,
    ``moderator`` the moderation pages only (see routers/admin)."""

    admin = "admin"
    moderator = "moderator"


class AdminAccount(Base):
    """A renar account's role in the admin panel, granted from the server
    shell (``uv run admin-grant``). No row means an ordinary user. The
    account's authenticator lives in ``user_authenticators``: every account
    may have one, and one with a role must. Every column depends on
    ``user_id`` alone."""

    __tablename__ = "admin_accounts"
    __table_args__ = (CheckConstraint("role IN ('admin', 'moderator')", name="ck_admin_accounts_role"),)

    user_id: Mapped[int] = mapped_column(ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
    role: Mapped[str] = mapped_column(String(20))
    granted_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)

    user: Mapped[User] = relationship(passive_deletes=True)


class UserAuthenticator(Base):
    """An account's authenticator (users/authenticator.py), shared by the app's
    sign-in and the admin panel's. Secrets are AES-256-GCM encrypted with a key
    kept outside the database (users/admin_crypto.py), so a dump alone can't
    make codes. ``secret_enc`` is the one in use (None: no authenticator);
    ``pending_secret_enc`` one being set up, until a code confirms it.
    ``last_step`` is the replay guard, stored so a restart doesn't forget which
    code was already used. A row is only cleared, never deleted (except with
    the account), so ``version`` only goes up: it is bumped whenever the secret
    changes, and sessions signed under an older one end. Every column depends
    on ``user_id`` alone."""

    __tablename__ = "user_authenticators"

    user_id: Mapped[int] = mapped_column(ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
    # nonce (12 bytes) followed by the ciphertext and its tag
    secret_enc: Mapped[bytes | None] = mapped_column(LargeBinary, nullable=True)
    pending_secret_enc: Mapped[bytes | None] = mapped_column(LargeBinary, nullable=True)
    version: Mapped[int] = mapped_column(Integer, default=0, server_default="0")
    last_step: Mapped[int | None] = mapped_column(BigInteger, nullable=True)


class AuthenticatorRecoveryCode(Base):
    """One recovery code of an account's authenticator (users/authenticator.py):
    a BLAKE3 hash, never the code, and when it was used. Deleted when the
    authenticator is turned off or reset."""

    __tablename__ = "authenticator_recovery_codes"
    __table_args__ = (UniqueConstraint("user_id", "code_hash", name="uq_authenticator_recovery_code"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("user_authenticators.user_id", ondelete="CASCADE"))
    code_hash: Mapped[str] = mapped_column(String(64))
    used_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)


class AdminDevice(Base):
    """A phone paired with an admin account (users/admin_devices.py): its
    name and the P-256 public key whose private half never leaves its secure
    hardware. Deleted with the account's role; removing the phone deletes the
    row, which ends its sessions."""

    __tablename__ = "admin_devices"

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("admin_accounts.user_id", ondelete="CASCADE"), index=True)
    name: Mapped[str] = mapped_column(String(60))
    # DER SubjectPublicKeyInfo, as Android's Keystore exports it
    public_key: Mapped[bytes] = mapped_column(LargeBinary)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    last_used_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # when its admin said "It was me" to the dashboard's new-phone notice (routers/admin/devices.py)
    acknowledged_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)


class EmailConfirmationCode(Base):
    """A one-time code proving ownership of an email address — registration,
    or either leg of the two-step email-change flow (update_profile in
    routers/auth.py). `code_hash` is bcrypt (see users/email_confirmation.py),
    never plaintext — unlike InviteCode above, this guards account takeover,
    not just registration gating. `attempts` caps brute-force guesses against
    the 6-digit space independently of `expires_at`; `consumed_at` makes a
    code single-use and lets a resend invalidate whatever it replaces without
    a delete (kept for audit)."""

    __tablename__ = "email_confirmation_codes"

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    code_hash: Mapped[str] = mapped_column(String(255))
    purpose: Mapped[str] = mapped_column(String(20))  # "register" | "change_authorize" | "change_confirm"
    attempts: Mapped[int] = mapped_column(Integer, default=0, server_default="0")
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
    consumed_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)

    user: Mapped[User] = relationship()


class LoginEvent(Base):
    """One row per successful login, kept so the admin panel can chart
    connections-per-day. Everything else the panel graphs (comments, library
    adds, watches) is derived from those tables' own timestamps; logins are the
    only activity with no other timestamped record, so they get this log.

    Append-only and low-volume (one row per login, not per request).
    """

    __tablename__ = "login_events"

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, index=True)


class ReleasedUsername(Base):
    """Cooldown record: a username that used to belong to a deleted account.
    Checked at registration (routers/auth.py's register) against
    SiteSettings.username_cooldown_days — stops a squatted-then-abandoned or
    just-deleted username from being immediately re-claimed by someone else.

    Written by users/accounts.py::delete_account right before the User row
    itself is removed (so it fires on self-service deletion, admin hard
    delete, and the unconfirmed-account/account-purge cleanup loops alike,
    since all three funnel through that one function). Intentionally has no
    FK to User — the user row is gone by the time this is written, the same
    "orphan by design" shape as InviteCode.created_by_user_id once nulled,
    except here there's nothing to null because nothing ever pointed here.
    Not unique on username: the same name can be released more than once
    over time as accounts come and go.
    """

    __tablename__ = "released_usernames"

    id: Mapped[int] = mapped_column(primary_key=True)
    username: Mapped[str] = mapped_column(String(50), index=True)
    # The cooldown holds every spelling with the same key (users/username_key.py).
    username_key: Mapped[str] = mapped_column(String, index=True)
    released_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, index=True)

    @validates("username")
    def _derive_username_key(self, _field: str, value: str) -> str:
        self.username_key = username_key(value)
        return value


class ModerationAction(enum.StrEnum):
    """What a moderator did. The action also says what the target is (a
    comment, a review, or the account itself), so no separate target type
    is stored."""

    comment_removed = "comment_removed"
    review_removed = "review_removed"
    account_suspended = "account_suspended"
    account_closed = "account_closed"
    username_reset = "username_reset"
    review_rights_withdrawn = "review_rights_withdrawn"
    comment_report_dismissed = "comment_report_dismissed"
    review_report_dismissed = "review_report_dismissed"
    profile_report_dismissed = "profile_report_dismissed"


class ModerationReason(enum.StrEnum):
    """Why: the rules of the Terms of Service's "Acceptable use" section,
    plus illegal content and, for a dismissed report, no breach found.
    ``parent_removed`` is not a breach: it is the reason a reply is removed
    along with the comment it answers (moderation/content_measures.py), and
    no moderator can pick it."""

    illegal_content = "illegal_content"
    no_rights = "no_rights"
    harassment = "harassment"
    hate_or_violence = "hate_or_violence"
    child_sexual_content = "child_sexual_content"
    spam = "spam"
    circumvention = "circumvention"
    scraping = "scraping"
    disruption = "disruption"
    no_breach = "no_breach"
    parent_removed = "parent_removed"


class MailStatus(enum.StrEnum):
    """Outcome of sending one e-mail (users/mailer.py). ``not_configured``
    means BREVO_API_KEY is unset, so the message was only logged;
    ``not_needed`` marks a decision with no statement to the user (a
    dismissed report leaves the content up)."""

    pending = "pending"
    sent = "sent"
    failed = "failed"
    not_configured = "not_configured"
    not_needed = "not_needed"


class ModerationDecision(Base):
    """One moderation decision and its statement of reasons (DSA art. 17):
    written by moderation/decisions.py for every moderation action in the
    admin panel, listed on the admin Decisions page, and deleted 6 months
    after the measure ends (privacy policy, Retention) by the account_purge
    task.

    ``user_id`` is the affected user and goes NULL when the account is
    deleted; ``username`` keeps who it was, as it was then, and ``new_username``
    the name a username_reset gave it, so the decision can still be checked if
    it is contested. ``content_excerpt`` is the only
    copy of user content kept: the removed text, cut to 300 characters, which
    the statement quotes. ``measure_ended_at`` is set at once for one-off
    measures (a removal, a closed account, a dismissed report) and when the
    measure is lifted for lasting ones (a suspension, withdrawn review
    rights)."""

    __tablename__ = "moderation_decisions"

    id: Mapped[int] = mapped_column(primary_key=True)
    action: Mapped[ModerationAction] = mapped_column(Enum(ModerationAction))
    reason: Mapped[ModerationReason] = mapped_column(Enum(ModerationReason))
    note: Mapped[str | None] = mapped_column(Text, nullable=True)
    moderator: Mapped[str] = mapped_column(String(255))
    user_id: Mapped[int | None] = mapped_column(ForeignKey("users.id", ondelete="SET NULL"), nullable=True, index=True)
    username: Mapped[str] = mapped_column(String(50))
    # The name a username_reset gave the account; NULL for every other action.
    new_username: Mapped[str | None] = mapped_column(String(50), nullable=True)
    target_id: Mapped[int | None] = mapped_column(Integer, nullable=True)
    content_excerpt: Mapped[str | None] = mapped_column(Text, nullable=True)
    from_report: Mapped[bool] = mapped_column(Boolean, default=False)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, index=True)
    measure_ended_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True, index=True)
    email_status: Mapped[MailStatus] = mapped_column(Enum(MailStatus), default=MailStatus.pending)
    # Cached: how many of ``reporters`` were sent their outcome (their
    # email_status is sent); kept current by moderation/decisions.py so the
    # Decisions page needs no join.
    reporters_notified: Mapped[int] = mapped_column(Integer, default=0)
    reporters: Mapped[list[ModerationDecisionReporter]] = relationship(
        back_populates="decision", cascade="all, delete-orphan"
    )


class ModerationDecisionReporter(Base):
    """One reporter told the outcome of a decision (DSA art. 16(5)), with
    the status of that one e-mail, so a failed one can be sent again without
    sending the others twice. Written by moderation/decisions.py when the
    decision is recorded; the reporter's row goes with the reporter's account
    and the decision's with its purge."""

    __tablename__ = "moderation_decision_reporters"
    __table_args__ = (UniqueConstraint("decision_id", "reporter_id", name="uq_decision_reporter"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    decision_id: Mapped[int] = mapped_column(ForeignKey("moderation_decisions.id", ondelete="CASCADE"), index=True)
    reporter_id: Mapped[int] = mapped_column(ForeignKey("users.id", ondelete="CASCADE"), index=True)
    email_status: Mapped[MailStatus] = mapped_column(Enum(MailStatus), default=MailStatus.pending)

    decision: Mapped[ModerationDecision] = relationship(back_populates="reporters")
    reporter: Mapped[User] = relationship()


class EndpointStat(Base):
    """Aggregated request counter: one row per (method, route template, user).

    Populated by UsageTrackingMiddleware. Keyed by the route *template*
    (`/media/{item_id}`, never `/media/42`) so the row count is bounded by the
    number of endpoints, not by traffic — one upserted row, never one row per
    request. `user_id` is null for anonymous/unauthenticated calls. Powers the
    admin usage dashboard's "requests by endpoint" graph and its per-endpoint
    (which users called it) drill-down.
    """

    __tablename__ = "endpoint_stats"
    # NULLS NOT DISTINCT: anonymous calls (user_id NULL) share one row per
    # route, so two racing first requests upsert the same row instead of
    # inserting two (a plain UNIQUE treats NULLs as distinct).
    __table_args__ = (
        UniqueConstraint("method", "path", "user_id", name="uq_endpoint_stat", postgresql_nulls_not_distinct=True),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    method: Mapped[str] = mapped_column(String(10))
    path: Mapped[str] = mapped_column(String(200), index=True)
    user_id: Mapped[int | None] = mapped_column(ForeignKey("users.id"), nullable=True, index=True)
    count: Mapped[int] = mapped_column(Integer, default=0)
    last_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class RequestDay(Base):
    """Per-user, per-day request counter — the time-series behind the admin
    panel's "requests per day" chart. One upserted row per (user, calendar day),
    so it's bounded by users × days, never by traffic. Only authenticated
    requests are counted (anonymous traffic isn't a user's activity);
    EndpointStat holds the per-endpoint totals, this holds the per-day totals.
    """

    __tablename__ = "request_days"
    __table_args__ = (UniqueConstraint("user_id", "day", name="uq_request_day"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"))
    day: Mapped[date] = mapped_column(Date, index=True)
    count: Mapped[int] = mapped_column(Integer, default=0)


class Genre(Base):
    """One genre label ("Drama", "Science Fiction"), shared by every title
    that carries it — titles link to it through the title_genres table.
    """

    __tablename__ = "genres"

    id: Mapped[int] = mapped_column(primary_key=True)
    name: Mapped[str] = mapped_column(String(100), unique=True, index=True)


title_genres = Table(
    "title_genres",
    Base.metadata,
    Column("title_id", ForeignKey("titles.id"), primary_key=True),
    # genre_id gets its own index: the composite PK only covers title_id-first
    # lookups, and genre deletes / by-genre queries filter on genre_id alone
    Column("genre_id", ForeignKey("genres.id"), primary_key=True, index=True),
)


class Company(Base):
    """A production company, shared by every title it made (item 64). The TMDB
    id is the identity; the name follows TMDB when it changes."""

    __tablename__ = "companies"

    id: Mapped[int] = mapped_column(primary_key=True)
    tmdb_id: Mapped[int] = mapped_column(Integer, unique=True, index=True)
    name: Mapped[str] = mapped_column(String(200))


class Network(Base):
    """A TV network that broadcast shows (item 64); same shape as Company."""

    __tablename__ = "networks"

    id: Mapped[int] = mapped_column(primary_key=True)
    tmdb_id: Mapped[int] = mapped_column(Integer, unique=True, index=True)
    name: Mapped[str] = mapped_column(String(200))


class Person(Base):
    """A cast member, director or creator, shared by every title they worked
    on (item 65). The TMDB id is the identity; name and photo follow TMDB."""

    __tablename__ = "people"

    id: Mapped[int] = mapped_column(primary_key=True)
    tmdb_id: Mapped[int] = mapped_column(Integer, unique=True, index=True)
    name: Mapped[str] = mapped_column(String(200))
    profile_path: Mapped[str | None] = mapped_column(String(300), nullable=True)
    # When an answer (a title's people, its credits, a season's guest stars)
    # last named this person. The title_gc task deletes a person no title
    # links once this is 30 days old, so a person id an answer just gave out
    # keeps naming the same person; None for rows from before it was kept.
    last_seen_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)


class TitlePerson(Base):
    """One person's part in one title. A person in two roles has two rows; the
    cast keep TMDB's order in ``position`` and the role's character name."""

    __tablename__ = "title_people"

    title_id: Mapped[int] = mapped_column(ForeignKey("titles.id"), primary_key=True)
    person_id: Mapped[int] = mapped_column(ForeignKey("people.id"), primary_key=True, index=True)
    role: Mapped[PersonRole] = mapped_column(Enum(PersonRole, name="personrole"), primary_key=True)
    position: Mapped[int] = mapped_column(Integer)
    character: Mapped[str | None] = mapped_column(String(300), nullable=True)

    person: Mapped[Person] = relationship()


title_companies = Table(
    "title_companies",
    Base.metadata,
    Column("title_id", ForeignKey("titles.id"), primary_key=True),
    Column("company_id", ForeignKey("companies.id"), primary_key=True, index=True),
)

title_networks = Table(
    "title_networks",
    Base.metadata,
    Column("title_id", ForeignKey("titles.id"), primary_key=True),
    Column("network_id", ForeignKey("networks.id"), primary_key=True, index=True),
)

# ISO 3166-1 alpha-2 codes. The names belong to the app's languages, so only
# the code is stored.
title_countries = Table(
    "title_countries",
    Base.metadata,
    Column("title_id", ForeignKey("titles.id"), primary_key=True),
    Column("country_code", String(2), primary_key=True, index=True),
)


class Author(Base):
    """A book's author, shared by every book they wrote (item 72). Open
    Library's author id is the identity when known; an author typed by hand
    has none and is the same author only by the exact (trimmed, single-spaced)
    name, so ``uq_author_name_unlinked`` keeps one row per such name."""

    __tablename__ = "authors"
    __table_args__ = (
        Index(
            "uq_author_name_unlinked",
            "name",
            unique=True,
            postgresql_where=column("openlibrary_author_id").is_(None),
        ),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    openlibrary_author_id: Mapped[str | None] = mapped_column(String(20), unique=True, nullable=True)
    name: Mapped[str] = mapped_column(String(300))


class TitleAuthor(Base):
    """One author of one book, in Open Library's order (``position``)."""

    __tablename__ = "title_authors"

    title_id: Mapped[int] = mapped_column(ForeignKey("titles.id", ondelete="CASCADE"), primary_key=True)
    author_id: Mapped[int] = mapped_column(ForeignKey("authors.id"), primary_key=True, index=True)
    position: Mapped[int] = mapped_column(SmallInteger)

    author: Mapped[Author] = relationship()


class Title(Base):
    """A film, show or book, shared across every user who tracks it.

    Identity is the tmdb_id when we have one (a book's: openlibrary_work_id);
    manually-entered items (or ones
    without a TMDB/catalog match) fall back to a normalized title_key. Either
    way, this row is the single source of truth for title/year/poster/genres/
    etc. — user-specific state lives on LibraryEntry instead.
    """

    __tablename__ = "titles"
    __table_args__ = (
        Index(
            "uq_title_tmdb",
            "media_type",
            "tmdb_id",
            unique=True,
            postgresql_where=column("tmdb_id").isnot(None),
        ),
        Index(
            "uq_title_openlibrary",
            "media_type",
            "openlibrary_work_id",
            unique=True,
            postgresql_where=column("openlibrary_work_id").isnot(None),
        ),
        CheckConstraint("page_count > 0", name="ck_title_page_count_positive"),
        CheckConstraint("tmdb_vote_count >= 0", name="ck_title_tmdb_vote_count"),
        Index(
            "uq_title_key",
            "media_type",
            "title_key",
            unique=True,
            postgresql_where=column("tmdb_id").is_(None),
        ),
        Index(
            "uq_title_tvdb",
            "media_type",
            "tvdb_id",
            unique=True,
            postgresql_where=column("tvdb_id").isnot(None),
        ),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    media_type: Mapped[MediaType] = mapped_column(Enum(MediaType))
    tmdb_id: Mapped[int | None] = mapped_column(Integer, nullable=True)
    # TheTVDB v4 series id — a fallback identity for a TV show TMDB hasn't
    # matched yet (see users/tvtime_import.py's TVDB fallback and
    # docs/design-decisions.md). Always None for films: TheTVDB doesn't
    # track movies. Superseded by tmdb_id the moment that resolves
    # (catalog/titles.py's backfill_title_tmdb_id) — kept around afterward
    # only as a harmless crosswalk, not re-read by app logic — but every
    # details sync still refreshes it from TMDB's own external_ids
    # (tmdb/tmdb_store.py's sync_title_details), collision-guarded against
    # the unique index the same way claim_number is.
    tvdb_id: Mapped[int | None] = mapped_column(Integer, nullable=True)
    # Cross-reference ids from TMDB's external_ids, synced alongside the rest
    # of sync_title_details — not an identity source (no unique index), just
    # cached so other integrations (OMDb for imdb_id, Wikipedia sitelinks for
    # wikidata_id) can look this title up without their own matching step.
    imdb_id: Mapped[str | None] = mapped_column(String(20), nullable=True)
    wikidata_id: Mapped[str | None] = mapped_column(String(20), nullable=True)
    # A book's identity (item 72): Open Library's work id ("OL45883W"), the
    # book across all its editions. None for films and shows.
    openlibrary_work_id: Mapped[str | None] = mapped_column(String(20), nullable=True)
    # A book's length: Open Library's number_of_pages_median. None otherwise.
    page_count: Mapped[int | None] = mapped_column(Integer, nullable=True)
    # How many votes TMDB has for it, as of its last details sync: read when somebody adds
    # the title (catalog/entry_snapshot.py), which must not wait for TMDB.
    tmdb_vote_count: Mapped[int | None] = mapped_column(Integer, nullable=True)
    # When this title's book <-> screen links were last asked of Wikidata
    # (item 75); None when never. Refreshed when 30 days old.
    adaptations_checked_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # When an answer (search, trending, popular, details) last showed this
    # title (item 84). A title nobody references and nobody has seen for 30
    # days is deleted by the title_gc task; None when it was never shown.
    last_seen_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    title_key: Mapped[str | None] = mapped_column(String(300), nullable=True)
    title: Mapped[str] = mapped_column(String(300))
    # TMDB's own original_title/original_name: language-independent, unlike
    # `title` above (TMDB's English name once its details are synced; until then
    # what the search or file that first named the title called it).
    original_title: Mapped[str | None] = mapped_column(String(300), nullable=True)
    year: Mapped[int | None] = mapped_column(Integer, nullable=True)
    poster_url: Mapped[str | None] = mapped_column(String(500), nullable=True)
    # Landscape backdrop/still, for full-bleed hero art — portrait poster_url
    # looks stretched and blurry when filled into a wide banner slot.
    backdrop_url: Mapped[str | None] = mapped_column(String(500), nullable=True)
    runtime_minutes: Mapped[int | None] = mapped_column(Integer, nullable=True)  # film total / tv per-episode
    total_episodes: Mapped[int | None] = mapped_column(Integer, nullable=True)
    total_seasons: Mapped[int | None] = mapped_column(Integer, nullable=True)
    overview: Mapped[str | None] = mapped_column(Text, nullable=True)
    tagline: Mapped[str | None] = mapped_column(String(500), nullable=True)
    # TMDB's production status verbatim ("Returning Series", "Ended",
    # "Canceled", ...): shown to users, and lets the notifier stop polling
    # finished shows.
    show_status: Mapped[str | None] = mapped_column(String(30), nullable=True)
    next_episode_air_date: Mapped[date | None] = mapped_column(Date, nullable=True)
    next_episode_season: Mapped[int | None] = mapped_column(Integer, nullable=True)
    next_episode_number: Mapped[int | None] = mapped_column(Integer, nullable=True)
    next_episode_name: Mapped[str | None] = mapped_column(String(300), nullable=True)
    # Film-only; TV release timing lives in next_episode_air_date above.
    release_date: Mapped[date | None] = mapped_column(Date, nullable=True)
    # ISO 639-1 language TMDB reports as the original one (item 64); not shown in the API yet.
    original_language: Mapped[str | None] = mapped_column(String(10), nullable=True)
    # Running total of every LibraryEntry.rating for this title, maintained
    # incrementally by a database trigger (see db_triggers.py's
    # RATING_AGGREGATES_TRIGGER_SQL) — same pattern as User.total_watch_minutes
    # above. /media/ratings reads these directly (average = rating_sum /
    # rating_count) instead of live-aggregating every rating for the title on
    # every request. BigInteger on the sum: a plain Integer overflows once a
    # single title's rating_count gets into the tens of millions.
    rating_sum: Mapped[int] = mapped_column(BigInteger, default=0, server_default="0")
    rating_count: Mapped[int] = mapped_column(Integer, default=0, server_default="0")
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, onupdate=utcnow)

    genre_rows: Mapped[list[Genre]] = relationship(secondary=title_genres, order_by=Genre.name)
    author_links: Mapped[list[TitleAuthor]] = relationship(
        order_by=TitleAuthor.position, cascade="all, delete-orphan", passive_deletes=True
    )

    @property
    def genres(self) -> list[str]:
        return [g.name for g in self.genre_rows]

    @property
    def authors(self) -> list[Author]:
        """A book's authors in Open Library's order; empty for films and shows."""
        return [link.author for link in self.author_links]


class Edition(Base):
    """One printing of a book (item 76), from Open Library: its own page
    count, ISBNs, publisher, year, language (Open Library's MARC code) and
    cover. A fact about the edition, shared by every reader who has it.
    An ISBN-13 names one edition: the first stored keeps it."""

    __tablename__ = "editions"
    __table_args__ = (CheckConstraint("page_count > 0", name="ck_edition_page_count_positive"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    title_id: Mapped[int] = mapped_column(ForeignKey("titles.id", ondelete="CASCADE"), index=True)
    openlibrary_edition_id: Mapped[str] = mapped_column(String(20), unique=True)
    isbn_13: Mapped[str | None] = mapped_column(String(13), unique=True, nullable=True)
    isbn_10: Mapped[str | None] = mapped_column(String(10), nullable=True)
    page_count: Mapped[int | None] = mapped_column(Integer, nullable=True)
    publisher: Mapped[str | None] = mapped_column(String(300), nullable=True)
    publish_year: Mapped[int | None] = mapped_column(Integer, nullable=True)
    language: Mapped[str | None] = mapped_column(String(3), nullable=True)
    cover_id: Mapped[int | None] = mapped_column(Integer, nullable=True)


class TitleAdaptation(Base):
    """A film or series based on a book (item 75), from Wikidata: a fact
    about two titles, read from both sides (the book's adaptations, the
    screen title's books). ``match`` is said from the book's side."""

    __tablename__ = "title_adaptations"
    __table_args__ = (CheckConstraint("source_title_id <> adaptation_title_id", name="ck_title_adaptation_two_titles"),)

    source_title_id: Mapped[int] = mapped_column(ForeignKey("titles.id", ondelete="CASCADE"), primary_key=True)
    adaptation_title_id: Mapped[int] = mapped_column(
        ForeignKey("titles.id", ondelete="CASCADE"), primary_key=True, index=True
    )
    match: Mapped[AdaptationMatch] = mapped_column(Enum(AdaptationMatch, name="adaptationmatch"))
    fetched_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class TitleRedirect(Base):
    """A title merged into another (item 84): the id it had points at the
    survivor, so an id a client holds keeps working. ``old_id`` is no
    foreign key, since the merged title's row is deleted. Chains are kept
    flat: a redirect always names a live title."""

    __tablename__ = "title_redirects"

    old_id: Mapped[int] = mapped_column(Integer, primary_key=True)
    new_id: Mapped[int] = mapped_column(ForeignKey("titles.id", ondelete="CASCADE"), index=True)


class TmdbCache(Base):
    """Persisted copy of a raw TMDB response for a tracked Title.

    Write-through cache, not source of truth: endpoints re-fetch from TMDB
    when a row is older than settings.tmdb_db_cache_hours and fall back to
    the stored payload when TMDB is unreachable, so detail pages keep
    working offline. Only titles somebody tracks/comments on get rows —
    explore browsing stays memory-cached only — so growth is bounded by
    the titles table. Registered as a deliberate cache in
    tests/test_normalization.py's spirit: payload is TMDB's data, not ours.
    """

    __tablename__ = "tmdb_cache"
    __table_args__ = (UniqueConstraint("title_id", "kind", "season", "language", name="uq_tmdb_cache_key"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    title_id: Mapped[int] = mapped_column(ForeignKey("titles.id"))
    kind: Mapped[str] = mapped_column(String(10))  # details | season | credits
    season: Mapped[int] = mapped_column(Integer, default=-1)  # -1 for non-season kinds (keeps the unique key simple)
    # app language code ("en", "gl", "pt", "es"); "en" is the source-of-truth
    # copy that also syncs the typed Title/Episode columns, see tmdb_store.py
    language: Mapped[str] = mapped_column(String(5), default="en")
    payload: Mapped[dict] = mapped_column(JSONB)
    fetched_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class Episode(Base):
    """One row = one TMDB-known episode of a tracked TV show: catalog data
    (air date, name) shared across every user who tracks the show, synced
    from TMDB season payloads. Not per-user watch state — see EpisodeWatch
    for "did this user watch it".
    """

    __tablename__ = "episodes"
    __table_args__ = (
        UniqueConstraint("title_id", "season", "episode_number", name="uq_episode_key"),
        CheckConstraint("runtime_minutes > 0", name="ck_episode_runtime_positive"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    title_id: Mapped[int] = mapped_column(ForeignKey("titles.id"))
    season: Mapped[int] = mapped_column(Integer)
    episode_number: Mapped[int] = mapped_column(Integer)
    name: Mapped[str | None] = mapped_column(String(300), nullable=True)
    air_date: Mapped[date | None] = mapped_column(Date, nullable=True, index=True)
    # minutes, positive; NULL when TMDB or TheTVDB gave none (item 62)
    runtime_minutes: Mapped[int | None] = mapped_column(Integer, nullable=True)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, onupdate=utcnow)


class EpisodeRatingAggregate(Base):
    """Running sum/count of every user's EpisodeWatch.rating for one
    (title, season, episode), maintained incrementally by a database
    trigger (see db_triggers.py's RATING_AGGREGATES_TRIGGER_SQL) — the
    per-episode counterpart to Title.rating_sum/rating_count above.
    /media/episode-ratings reads this directly instead of live-joining
    every EpisodeWatch row for the episode on every request.

    Deliberately its own table rather than columns on Episode: EpisodeWatch
    only carries (media_item_id, season, episode) — not an Episode.id FK —
    so a rating can arrive (and needs somewhere to land) before that
    episode's TMDB catalog row has ever been synced into `episodes`. The
    trigger upserts a row here lazily, on that episode's first rating.
    """

    __tablename__ = "episode_rating_aggregates"
    __table_args__ = (UniqueConstraint("title_id", "season", "episode", name="uq_episode_rating_aggregate"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    title_id: Mapped[int] = mapped_column(ForeignKey("titles.id"))
    season: Mapped[int] = mapped_column(Integer)
    episode: Mapped[int] = mapped_column(Integer)
    rating_sum: Mapped[int] = mapped_column(BigInteger, default=0, server_default="0")
    rating_count: Mapped[int] = mapped_column(Integer, default=0, server_default="0")


def prefetch_episode_cache(db: Session, title_ids: Iterable[int | None]) -> None:
    """Batch-loads every episode for the given titles in one query and
    stashes them on the session, keyed by title_id.

    LibraryEntry's episode-derived properties (current_episode_name,
    next_episode, ...) read from this cache when present instead of each
    issuing their own query — without it, listing a library with N
    in-progress shows fires up to 4*N per-row queries (and repeated full
    per-show episode scans), which is what makes an unfiltered library
    listing crawl for large libraries.
    """
    ids = {tid for tid in title_ids if tid is not None}
    if not ids:
        return
    cache: dict[int, list[Episode]] = db.info.setdefault("episode_cache_by_title", {})
    ids -= cache.keys()
    if not ids:
        return
    for tid in ids:
        cache[tid] = []
    episodes = (
        db.query(Episode).filter(Episode.title_id.in_(ids)).order_by(Episode.season, Episode.episode_number).all()
    )
    for ep in episodes:
        cache[ep.title_id].append(ep)


class ExternalImage(Base):
    """Maps an external image (TMDB poster/still) to a row in the
    content-addressed image store, so all cached image bytes live in one
    place (media/images) and identical files are stored once.
    """

    __tablename__ = "external_images"
    __table_args__ = (UniqueConstraint("source", "key", name="uq_external_image"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    source: Mapped[str] = mapped_column(String(20))  # tmdb | openlibrary
    key: Mapped[str] = mapped_column(String(255))  # e.g. "w342/abc.jpg" or a cover id
    image_id: Mapped[int] = mapped_column(ForeignKey("images.id"), index=True)

    image: Mapped[Image] = relationship()


class LibraryEntry(Base):
    """One user's personal tracking of a Title: status, rating, notes,
    progress, favorite. Title/year/poster/etc. are NOT here — they live on
    the shared Title row and are immutable through this entry.
    """

    __tablename__ = "media_items"
    __table_args__ = (
        UniqueConstraint("user_id", "title_id", name="uq_user_title"),
        CheckConstraint("rating BETWEEN 1 AND 100", name="ck_media_item_rating_range"),
        CheckConstraint("pages_read >= 0", name="ck_media_item_pages_read"),
        CheckConstraint("edition_pages > 0", name="ck_media_item_edition_pages"),
        CheckConstraint("renar_trackers_at_add >= 0", name="ck_media_item_renar_trackers_at_add"),
        CheckConstraint("tmdb_votes_at_add >= 0", name="ck_media_item_tmdb_votes_at_add"),
        Index("ix_media_items_user_id_status", "user_id", "status"),
        Index("ix_media_items_user_id_updated_at", "user_id", "updated_at"),
        Index("ix_media_items_user_id_last_watched_at", "user_id", "last_watched_at"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"))
    title_id: Mapped[int] = mapped_column(ForeignKey("titles.id"), index=True)
    url: Mapped[str | None] = mapped_column(String(500), nullable=True)  # optional personal link for the item
    status: Mapped[WatchStatus] = mapped_column(Enum(WatchStatus), default=WatchStatus.want_to_watch)
    rating: Mapped[int | None] = mapped_column(Integer, nullable=True)  # 1-100
    notes: Mapped[str | None] = mapped_column(Text, nullable=True)
    # Coarse TV-show progress. These are user-asserted facts, NOT caches: a
    # user can track "I'm 37 episodes in" without recording which episodes
    # (episode_watches rows). When per-episode rows DO exist, _sync_progress
    # recomputes these from them (one-way, single write path) — that derived
    # case is a registered exception in tests/test_normalization.py.
    current_season: Mapped[int | None] = mapped_column(Integer, nullable=True)
    current_episode: Mapped[int | None] = mapped_column(Integer, nullable=True)
    episodes_watched: Mapped[int] = mapped_column(Integer, default=0)
    # A book's progress (item 72), its own column so pages never count as
    # episodes; may pass the page total (a miscounted edition).
    # server default only: rows written by older code (and migration tests) get 0 too
    pages_read: Mapped[int] = mapped_column(Integer, server_default="0")
    # The pages of the user's own copy, when it differs from the title's count.
    edition_pages: Mapped[int | None] = mapped_column(Integer, nullable=True)
    # Which edition the reader has (item 76), and how it was chosen. A source
    # without an edition is a guess that found none.
    edition_id: Mapped[int | None] = mapped_column(
        ForeignKey("editions.id", ondelete="SET NULL"), nullable=True, index=True
    )
    edition_source: Mapped[EditionSource | None] = mapped_column(
        Enum(EditionSource, name="editionsource"), nullable=True
    )
    # The Open Library edition a Renar import named while Open Library was down:
    # its details never come from the file, so it waits here for the daily
    # book_edition_guess task. Gone once an edition is chosen in any way.
    wanted_edition_id: Mapped[str | None] = mapped_column(String(20), nullable=True)
    # Set only when the user actually marks an episode (or, for a film, the
    # item itself) watched/rewatched — unlike updated_at, this deliberately
    # does NOT move on a favorite toggle, rating, note, or status edit, so
    # Home's "in progress" ordering can reflect genuine watch activity only.
    last_watched_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    is_favorite: Mapped[bool] = mapped_column(Boolean, default=False)
    # Premium-only poster override, always a stored image (TMDB alternates are
    # downloaded into the store, uploads land there directly). Per-entry, so it
    # never touches the shared Title row; kept but not served once premium lapses.
    custom_poster_image_id: Mapped[int | None] = mapped_column(ForeignKey("images.id"), nullable=True, index=True)
    # Premium-only backdrop override, same shape/rules as custom_poster_image_id.
    custom_backdrop_image_id: Mapped[int | None] = mapped_column(ForeignKey("images.id"), nullable=True, index=True)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, onupdate=utcnow)

    # How known the title was when this entry was made (catalog/entry_snapshot.py). None is
    # unknown, never zero: an entry from before these were kept, or a title without votes.
    renar_trackers_at_add: Mapped[int | None] = mapped_column(Integer, nullable=True)
    tmdb_votes_at_add: Mapped[int | None] = mapped_column(Integer, nullable=True)

    owner: Mapped[User] = relationship(back_populates="library_entries")
    title_ref: Mapped[Title] = relationship()
    custom_poster_image: Mapped[Image | None] = relationship(foreign_keys=[custom_poster_image_id])
    custom_backdrop_image: Mapped[Image | None] = relationship(foreign_keys=[custom_backdrop_image_id])
    edition: Mapped[Edition | None] = relationship()
    episode_watches: Mapped[list[EpisodeWatch]] = relationship(back_populates="item", cascade="all, delete-orphan")
    season_ratings: Mapped[list[SeasonRating]] = relationship(back_populates="item", cascade="all, delete-orphan")
    watch_events: Mapped[list[WatchEvent]] = relationship(cascade="all, delete-orphan")
    status_changes: Mapped[list["StatusChange"]] = relationship(  # noqa: UP037 — forward ref, declared below
        cascade="all, delete-orphan", passive_deletes=True
    )
    notifications: Mapped[list[Notification]] = relationship(cascade="all, delete-orphan")
    # Quoted forward reference: EpisodeCustomStill is declared further down
    # this module, so the name doesn't exist yet at class-body evaluation
    # time — SQLAlchemy's registry resolves the string later.
    #
    # This relationship exists purely for the cascade. Without it, an entry
    # carrying a custom episode still had no path to remove its
    # episode_custom_stills rows, and there is no DB-level ON DELETE CASCADE
    # either — so DELETE /media/{item_id} died on a ForeignKeyViolation (500)
    # for any premium user who had ever set one. Fuzz-discovered.
    # (users/accounts.py deletes these in bulk before purging an account; that
    # path predates this relationship and stays as-is because it also has to
    # collect the still image IDs for GC.)
    episode_custom_stills: Mapped[list["EpisodeCustomStill"]] = relationship(  # noqa: UP037 — forward ref; removing quotes causes NameError at class body eval
        cascade="all, delete-orphan"
    )

    @validates("edition_source")
    def _edition_chosen(self, _key: str, source: EditionSource | None) -> EditionSource | None:
        self.wanted_edition_id = None
        return source

    # ---- convenience passthroughs so callers can keep reading item.title, item.year, etc. ----
    @property
    def media_type(self) -> MediaType:
        return self.title_ref.media_type

    @property
    def title(self) -> str:
        return self.title_ref.title

    @property
    def original_title(self) -> str | None:
        return self.title_ref.original_title

    @property
    def display_title(self) -> str:
        """The title's name in the requesting user's language, when known.

        list_media stamps `_display_title` per-request (from cached TMDB
        translations); everything else — including plain ORM access outside
        that endpoint — falls back to the shared Title.title.
        """
        return getattr(self, "_display_title", None) or self.title_ref.title

    @property
    def year(self) -> int | None:
        return self.title_ref.year

    @property
    def custom_poster_url(self) -> str | None:
        """The stored override itself, regardless of premium state — the
        poster picker needs to show it even while premium is lapsed."""
        return f"/images/{self.custom_poster_image.hash}" if self.custom_poster_image else None

    @property
    def custom_poster_artwork_id(self) -> str | None:
        """The catalog artwork the current custom poster was picked from, when
        known — lets the alternates picker highlight the active tile. None for
        an uploaded poster or one set before Image.source_url existed."""
        return artwork_id_of_source(self.custom_poster_image.source_url) if self.custom_poster_image else None

    @property
    def poster_url(self) -> str | None:
        if self.custom_poster_image is not None and self.owner.is_premium:
            return self.custom_poster_url
        return title_image_url(self.title_id, "poster") if self.title_ref.poster_url else None

    @property
    def custom_backdrop_url(self) -> str | None:
        """The stored override itself, regardless of premium state — the
        backdrop picker needs to show it even while premium is lapsed."""
        return f"/images/{self.custom_backdrop_image.hash}" if self.custom_backdrop_image else None

    @property
    def custom_backdrop_artwork_id(self) -> str | None:
        """Same as `custom_poster_artwork_id`, for the backdrop override."""
        return artwork_id_of_source(self.custom_backdrop_image.source_url) if self.custom_backdrop_image else None

    @property
    def backdrop_url(self) -> str | None:
        if self.custom_backdrop_image is not None and self.owner.is_premium:
            return self.custom_backdrop_url
        return title_image_url(self.title_id, "backdrop", BACKDROP_SIZE) if self.title_ref.backdrop_url else None

    @property
    def _episodes(self) -> list[Episode]:
        """This title's episodes, sorted by (season, episode_number).

        Serves from the per-request cache `prefetch_episode_cache` fills in
        (so listing a whole library issues one batched query instead of one
        per row); falls back to a direct per-title query when no cache was
        primed (single-entry reads etc).
        """
        session = object_session(self)
        if session is None:
            return []
        cache = session.info.get("episode_cache_by_title")
        if cache is not None:
            return cache.get(self.title_id, [])
        return (
            session.query(Episode)
            .filter_by(title_id=self.title_id)
            .order_by(Episode.season, Episode.episode_number)
            .all()
        )

    @property
    def current_episode_name(self) -> str | None:
        if self.current_season is None or self.current_episode is None:
            return None
        for ep in self._episodes:
            if ep.season == self.current_season and ep.episode_number == self.current_episode:
                return ep.name
        return None

    @property
    def _next_episode_row(self) -> Episode | None:
        """The episode right after current_season/current_episode in the
        show's catalog order — "next to watch", not "last watched"."""
        episodes = self._episodes
        if not episodes:
            return None
        if self.current_season is None or self.current_episode is None:
            return episodes[0]
        for i, ep in enumerate(episodes):
            if ep.season == self.current_season and ep.episode_number == self.current_episode:
                return episodes[i + 1] if i + 1 < len(episodes) else None
        return episodes[0]

    @property
    def next_season(self) -> int | None:
        ep = self._next_episode_row
        return ep.season if ep else None

    @property
    def next_episode(self) -> int | None:
        ep = self._next_episode_row
        return ep.episode_number if ep else None

    @property
    def next_episode_name(self) -> str | None:
        ep = self._next_episode_row
        return ep.name if ep else None

    def _season_total(self, season: int, number: int | None) -> int | None:
        """How many episodes of the season have aired, but never fewer than
        there are up to ``number``, the episode the total is shown beside: it
        can be one still to air, or one watched before its date."""
        episodes = [ep for ep in self._episodes if ep.season == season]
        today = utc_today()
        aired = sum(1 for ep in episodes if ep.air_date is not None and ep.air_date <= today)
        reached = sum(1 for ep in episodes if number is not None and ep.episode_number <= number)
        return max(aired, reached) or None

    @property
    def next_season_total_episodes(self) -> int | None:
        """Aired episodes of the season the next episode is in (_season_total),
        for a season-scoped progress bar next to the next-episode label."""
        ep = self._next_episode_row
        return self._season_total(ep.season, ep.episode_number) if ep else None

    @property
    def _episode_counts(self) -> EpisodeCounts:
        """Its counts by the rules of catalog/progress.py: the ones
        prefetch_episode_counts kept for a whole page, else counted now."""
        from .catalog.progress import EpisodeCounts, episode_counts  # progress.py imports the models

        session = object_session(self)
        if session is None:
            return EpisodeCounts()
        kept = session.info.get("episode_counts_by_entry", {})
        if self.id in kept:
            return kept[self.id]
        return episode_counts(session, LibraryEntry.id == self.id).get(self.id, EpisodeCounts())

    @property
    def episodes_aired(self) -> int | None:
        return self._episode_counts.aired

    @property
    def episodes_left(self) -> int | None:
        return self._episode_counts.left

    @property
    def runtime_minutes(self) -> int | None:
        return self.title_ref.runtime_minutes

    @property
    def total_episodes(self) -> int | None:
        return self.title_ref.total_episodes

    @property
    def total_seasons(self) -> int | None:
        return self.title_ref.total_seasons

    @property
    def current_season_total_episodes(self) -> int | None:
        """Aired episodes of the season the user is currently on
        (_season_total), for a season-scoped progress bar (distinct from the
        whole-show total)."""
        if self.current_season is None:
            return None
        return self._season_total(self.current_season, self.current_episode)

    @property
    def overview(self) -> str | None:
        return self.title_ref.overview

    @property
    def tagline(self) -> str | None:
        return self.title_ref.tagline

    @property
    def show_status(self) -> str | None:
        return self.title_ref.show_status

    @property
    def release_date(self) -> date | None:
        return self.title_ref.release_date

    @property
    def genres(self) -> list[str]:
        return self.title_ref.genres

    @property
    def page_count(self) -> int | None:
        return self.title_ref.page_count

    @property
    def authors(self) -> list[Author]:
        return self.title_ref.authors

    @property
    def pages_total(self) -> int | None:
        """Pages of the user's copy: their own count, else their edition's, else the title's."""
        edition_pages = self.edition.page_count if self.edition is not None else None
        return self.edition_pages or edition_pages or self.title_ref.page_count

    @property
    def progress_percent(self) -> int | None:
        """Pages read out of pages_total, rounded down and capped at 100."""
        total = self.pages_total
        return min(100, self.pages_read * 100 // total) if total else None


class StreamingProvider(Base):
    """A streaming service TMDB lists (item 66), or a platform of tmdb/own_services.py (a
    disc, Jellyfin…). The id is TMDB's provider id, or the one given there, so a service is
    the same row for every user; the logo is TMDB's path, not a copy."""

    __tablename__ = "streaming_providers"

    id: Mapped[int] = mapped_column(Integer, primary_key=True)
    name: Mapped[str] = mapped_column(String(100))
    logo_path: Mapped[str | None] = mapped_column(String(300), nullable=True)


class EpisodeWatch(Base):
    """One row = this episode of this (user-owned) show was watched."""

    __tablename__ = "episode_watches"
    __table_args__ = (
        UniqueConstraint("media_item_id", "season", "episode", name="uq_item_episode"),
        CheckConstraint("rating BETWEEN 1 AND 100", name="ck_episode_watch_rating_range"),
        CheckConstraint("utc_offset_minutes BETWEEN -840 AND 840", name="ck_episode_watch_utc_offset_range"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    media_item_id: Mapped[int] = mapped_column(ForeignKey("media_items.id"))
    season: Mapped[int] = mapped_column(Integer)
    episode: Mapped[int] = mapped_column(Integer)
    rating: Mapped[int | None] = mapped_column(Integer, nullable=True)  # 1-100
    watched_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    # The caller's clock when the watch was made, minutes east of UTC (item 59);
    # NULL when unknown: old rows, imports, apps that send no X-UTC-Offset header.
    utc_offset_minutes: Mapped[int | None] = mapped_column(SmallInteger, nullable=True)
    date_origin: Mapped[DateOrigin | None] = mapped_column(Enum(DateOrigin, name="dateorigin"), nullable=True)
    # Where it was watched (item 66): the screen and the platform, each NULL when not said.
    screen: Mapped[WatchScreen | None] = mapped_column(Enum(WatchScreen, name="watchscreen"), nullable=True)
    provider_id: Mapped[int | None] = mapped_column(ForeignKey("streaming_providers.id"), nullable=True)

    item: Mapped[LibraryEntry] = relationship(back_populates="episode_watches")
    provider: Mapped[StreamingProvider | None] = relationship()


class SeasonRating(Base):
    """The owner's 1-100 grade for one whole season of a show in their
    library. One row per (library entry, season): the grade is a fact about
    that pair alone, not derived from the episodes' ratings and not tied to
    any one of them, so it gets its own table rather than a column on
    episode_watches (per episode) or media_items (per title).
    """

    __tablename__ = "season_ratings"
    __table_args__ = (
        UniqueConstraint("media_item_id", "season", name="uq_item_season_rating"),
        CheckConstraint("rating BETWEEN 1 AND 100", name="ck_season_rating_range"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    media_item_id: Mapped[int] = mapped_column(ForeignKey("media_items.id"))
    season: Mapped[int] = mapped_column(Integer)
    rating: Mapped[int] = mapped_column(Integer)  # 1-100
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, onupdate=utcnow)

    item: Mapped[LibraryEntry] = relationship(back_populates="season_ratings")


class EpisodeCustomStill(Base):
    """Premium per-episode still override, same shape/rules as
    LibraryEntry.custom_backdrop_image_id: a TMDB alternate downloaded
    server-side into the image store. Kept separate from EpisodeWatch since a
    still can be set on an episode the user hasn't watched yet, and a row
    here must never be mistaken for "this episode was watched"."""

    __tablename__ = "episode_custom_stills"
    __table_args__ = (UniqueConstraint("media_item_id", "season", "episode", name="uq_item_episode_custom_still"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    media_item_id: Mapped[int] = mapped_column(ForeignKey("media_items.id"))
    season: Mapped[int] = mapped_column(Integer)
    episode: Mapped[int] = mapped_column(Integer)
    still_image_id: Mapped[int] = mapped_column(ForeignKey("images.id"), index=True)

    still_image: Mapped[Image] = relationship()


class WatchEvent(Base):
    """One row = one watch of this item (or episode), including rewatches.

    Unlike EpisodeWatch (at most one row per episode = "currently watched"),
    this is an append-only log: rewatching an episode or a whole film just
    adds another row here. season/episode are both null for a whole-item
    (film) watch event.

    rating is the per-watch-through rating (1-100), the source of truth for
    rating history. LibraryEntry.rating / EpisodeWatch.rating are a denormalized
    cache of the latest WatchEvent.rating for their scope, kept in sync by
    _write_rating() in routers/media.py — see docs/design-decisions.md.

    is_initial distinguishes the first-watch event (True) from rewatches (NULL).
    Older rows created before this column was added are NULL and treated as
    rewatches for backward compat. This flag drives the rewatch_count display:
    only events where is_initial IS NOT TRUE are counted.
    """

    __tablename__ = "watch_events"
    __table_args__ = (
        CheckConstraint("rating BETWEEN 1 AND 100", name="ck_watch_event_rating_range"),
        CheckConstraint("utc_offset_minutes BETWEEN -840 AND 840", name="ck_watch_event_utc_offset_range"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    media_item_id: Mapped[int] = mapped_column(ForeignKey("media_items.id"), index=True)
    season: Mapped[int | None] = mapped_column(Integer, nullable=True)
    episode: Mapped[int | None] = mapped_column(Integer, nullable=True)
    watched_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    rating: Mapped[int | None] = mapped_column(Integer, nullable=True)  # 1-100; see class docstring
    is_initial: Mapped[bool | None] = mapped_column(Boolean, nullable=True)  # True = first watch; NULL = rewatch
    utc_offset_minutes: Mapped[int | None] = mapped_column(SmallInteger, nullable=True)  # see EpisodeWatch
    date_origin: Mapped[DateOrigin | None] = mapped_column(Enum(DateOrigin, name="dateorigin"), nullable=True)
    screen: Mapped[WatchScreen | None] = mapped_column(
        Enum(WatchScreen, name="watchscreen"), nullable=True
    )  # see EpisodeWatch
    provider_id: Mapped[int | None] = mapped_column(ForeignKey("streaming_providers.id"), nullable=True)
    provider: Mapped[StreamingProvider | None] = relationship()


class StatusChange(Base):
    """One row = a title's entry got this status at this moment (item 58).

    Written by the trigger on media_items (STATUS_HISTORY_TRIGGER_SQL), never
    by application code, so every write path records it. The previous status
    is not stored: it is the row before this one. changed_at is NULL when the
    moment is unknown (an entry that existed before this was recorded, or a
    status an import set without a date).
    """

    __tablename__ = "status_changes"
    __table_args__ = (Index("ix_status_changes_media_item_id_changed_at", "media_item_id", "changed_at"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    media_item_id: Mapped[int] = mapped_column(ForeignKey("media_items.id", ondelete="CASCADE"))
    status: Mapped[WatchStatus] = mapped_column(Enum(WatchStatus, name="watchstatus", create_type=False))
    changed_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)


class Follow(Base):
    __tablename__ = "follows"
    __table_args__ = (
        UniqueConstraint("follower_id", "followed_id", name="uq_follow_pair"),
        CheckConstraint("follower_id <> followed_id", name="ck_follow_not_self"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    follower_id: Mapped[int] = mapped_column(ForeignKey("users.id"))
    followed_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class UserBlock(Base):
    """One user blocking another: one row per (blocker, blocked). The effect
    is symmetric (neither sees the other's comments, reviews or profile, see
    social/blocks.py), but who blocked whom is kept because only the blocker
    may undo it. The only key is the pair (`id` is a surrogate) and
    `created_at` depends on the whole pair.
    """

    __tablename__ = "user_blocks"
    __table_args__ = (
        UniqueConstraint("blocker_id", "blocked_id", name="uq_user_block_pair"),
        CheckConstraint("blocker_id <> blocked_id", name="ck_user_block_not_self"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    blocker_id: Mapped[int] = mapped_column(ForeignKey("users.id"))
    blocked_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class UserReport(Base):
    """A user flagging another user's profile (username, avatar, background)
    for moderator attention. One row per (reported user, reporter): repeat
    reports are no-ops. Surfaced on the admin "Reported users" page; nothing
    is hidden automatically.
    """

    __tablename__ = "user_reports"
    __table_args__ = (
        UniqueConstraint("reported_user_id", "reporter_id", name="uq_user_report"),
        CheckConstraint("reported_user_id <> reporter_id", name="ck_user_report_not_self"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    reported_user_id: Mapped[int] = mapped_column(ForeignKey("users.id"))
    reporter_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    reason: Mapped[str] = mapped_column(String(500), default="")
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class List(Base):
    """A user-made collection of titles (routers/lists.py), independent of
    LibraryEntry's own tracking status — a title can sit in any number of a
    user's lists regardless of whether/how they're tracking it. Items are
    ordered (see ListItem.position, mutated by the reorder endpoint).
    """

    __tablename__ = "lists"

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    name: Mapped[str] = mapped_column(String(100))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, onupdate=utcnow)

    items: Mapped[list[ListItem]] = relationship(back_populates="list", cascade="all, delete-orphan")


class ListItem(Base):
    """One title within a List, in manually-chosen order (position — an
    integer sequence rewritten wholesale by the reorder endpoint, not an
    ordering derived from created_at). Unique on (list_id, title_id): a title
    can't appear twice in the same list.
    """

    __tablename__ = "list_items"
    __table_args__ = (UniqueConstraint("list_id", "title_id", name="uq_list_item"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    list_id: Mapped[int] = mapped_column(ForeignKey("lists.id"))
    title_id: Mapped[int] = mapped_column(ForeignKey("titles.id"), index=True)
    position: Mapped[int] = mapped_column(Integer, default=0)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)

    list: Mapped[List] = relationship(back_populates="items")
    title_ref: Mapped[Title] = relationship()


class Review(Base):
    """A longer, considered write-up on a title — distinct from the casual
    Comment thread. Restricted: only posted by users with a ReviewWhitelist
    row (routers/reviews.py checks this at create time). One review per
    (user, title) — edited/deleted in place rather than allowing repeats.
    Carries its own 1-100 rating, same scale as LibraryEntry.rating, but a
    separate fact (a review's own graded opinion, not a copy of the user's
    tracking-entry rating).
    """

    __tablename__ = "reviews"
    __table_args__ = (
        UniqueConstraint("user_id", "title_id", name="uq_review_user_title"),
        CheckConstraint("rating BETWEEN 1 AND 100", name="ck_review_rating_range"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"))
    title_id: Mapped[int] = mapped_column(ForeignKey("titles.id"), index=True)
    text: Mapped[str] = mapped_column(Text)
    rating: Mapped[int] = mapped_column(Integer)  # 1-100
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, onupdate=utcnow)

    author: Mapped[User] = relationship()
    title_ref: Mapped[Title] = relationship()
    likes: Mapped[list[ReviewLike]] = relationship(back_populates="review", cascade="all, delete-orphan")
    reports: Mapped[list[ReviewReport]] = relationship(back_populates="review", cascade="all, delete-orphan")


class ReviewLike(Base):
    """A user's reaction to a review: +1 (like) or -1 (dislike). Same shape
    as CommentLike: one row per (review, user), and reacting the other way
    flips this row's value rather than adding a second one, so a user can
    never both like and dislike the same review.
    """

    __tablename__ = "review_likes"
    __table_args__ = (
        UniqueConstraint("review_id", "user_id", name="uq_review_like"),
        CheckConstraint("value IN (-1, 1)", name="ck_review_like_value"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    review_id: Mapped[int] = mapped_column(ForeignKey("reviews.id"))
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    value: Mapped[int] = mapped_column(Integer, default=1)

    review: Mapped[Review] = relationship(back_populates="likes")
    # the reacting account: a banned one's reaction is left out of the counts
    user: Mapped[User] = relationship()


class ReviewReport(Base):
    """A user flagging a review for moderator attention. Same shape as
    CommentReport: one row per (review, reporter), repeat reports are
    no-ops. Surfaced on the admin "Reported reviews" page.
    """

    __tablename__ = "review_reports"
    __table_args__ = (UniqueConstraint("review_id", "reporter_id", name="uq_review_report"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    review_id: Mapped[int] = mapped_column(ForeignKey("reviews.id"))
    # named for what it is (as in UserReport), not `user_id`: that would read
    # as a copy of reviews.user_id, the review's author
    reporter_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    reason: Mapped[str] = mapped_column(String(500), default="")
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)

    review: Mapped[Review] = relationship(back_populates="reports")


class TesterInvite(Base):
    """An address promised the tester perks that no account has proved yet
    (users/testers.py). The row goes when one does: the fact is then the
    account's (User.tester_since), and nobody's address is kept twice."""

    __tablename__ = "tester_invites"
    __table_args__ = (CheckConstraint("email = lower(btrim(email))", name="ck_tester_invites_email_normalized"),)

    email: Mapped[str] = mapped_column(String(255), primary_key=True)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class ReviewWhitelist(Base):
    """One row per user allowed to post a Review — a hand-picked allow-list
    (admin-managed, routers/admin/users.py), not a self-service perk. Kept as
    its own table rather than a boolean flag on User so it can later carry
    metadata (who granted it, when) without widening User itself.
    """

    __tablename__ = "review_whitelist"
    # A named constraint plus a plain index, as the migration built them
    # (88137cd72bc2), not one unique index.
    __table_args__ = (UniqueConstraint("user_id", name="uq_review_whitelist_user_id"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class Comment(Base):
    """Comments attach to a global Title row (shared across users), optionally
    scoped to one (season, episode). The API still addresses threads by
    (media_type, tmdb_id-or-title); the router resolves that to a Title.

    Replies are comments whose parent_id points at another comment in the same
    thread (arbitrary depth). Only a root comment (parent_id is NULL) stores
    title_id/season/episode: a reply's scope is the thread it belongs to, a
    fact about its root, not independent data about the reply row itself —
    storing a copy on every reply would be a transitive dependency (BCNF).
    comment_threads.resolve_root_scope() derives it by walking parent_id up
    to the root instead. Deleting a comment deletes its whole reply subtree.

    A row without a user_id is a placeholder: its author deleted their account
    while other people's replies hung from it (social/comment_placeholders.py).
    It holds no text, likes or reports, only the replies.
    """

    __tablename__ = "comments"
    __table_args__ = (
        Index("ix_comment_target", "title_id", "season", "episode"),
        # The root/reply invariant the docstring describes, enforced by the database too.
        CheckConstraint("parent_id IS NOT NULL OR title_id IS NOT NULL", name="ck_comments_root_has_title"),
        CheckConstraint(
            "parent_id IS NULL OR (title_id IS NULL AND season IS NULL AND episode IS NULL)",
            name="ck_comments_reply_unscoped",
        ),
        CheckConstraint("user_id IS NOT NULL OR text = ''", name="ck_comments_placeholder_empty"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    # NULL only on a placeholder — see class docstring.
    user_id: Mapped[int | None] = mapped_column(ForeignKey("users.id"), nullable=True, index=True)
    # Non-null only on root comments (parent_id is NULL) — see class docstring.
    title_id: Mapped[int | None] = mapped_column(ForeignKey("titles.id"), nullable=True)
    parent_id: Mapped[int | None] = mapped_column(ForeignKey("comments.id"), nullable=True, index=True)
    season: Mapped[int | None] = mapped_column(Integer, nullable=True)
    episode: Mapped[int | None] = mapped_column(Integer, nullable=True)
    text: Mapped[str] = mapped_column(Text)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)

    author: Mapped[User | None] = relationship()
    title_ref: Mapped[Title | None] = relationship()
    likes: Mapped[list[CommentLike]] = relationship(back_populates="comment", cascade="all, delete-orphan")
    reports: Mapped[list[CommentReport]] = relationship(back_populates="comment", cascade="all, delete-orphan")
    parent: Mapped[Comment | None] = relationship(back_populates="replies", remote_side="Comment.id")
    replies: Mapped[list[Comment]] = relationship(
        back_populates="parent",
        cascade="all, delete-orphan",
        order_by="Comment.created_at",
    )


class Notification(Base):
    """In-app notification, e.g. a new episode of a tracked show aired."""

    __tablename__ = "notifications"
    __table_args__ = (
        UniqueConstraint(
            "user_id",
            "media_item_id",
            "season",
            "episode",
            "kind",
            name="uq_notification_event",
        ),
        # Backs list_notifications' unread_only filter and unread_count — both
        # filter (user_id, read) together, so the composite index serves both
        # instead of a standalone `read` index (low-cardinality, near-useless
        # alone) plus a separate scan on user_id.
        Index("ix_notifications_user_id_read", "user_id", "read"),
        # Backs list_notifications' default order (user_id filter + created_at
        # desc), same pattern as LibraryEntry.ix_media_items_user_id_updated_at.
        Index("ix_notifications_user_id_created_at", "user_id", "created_at"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"))
    media_item_id: Mapped[int | None] = mapped_column(ForeignKey("media_items.id"), nullable=True, index=True)
    kind: Mapped[str] = mapped_column(String(30), default="new_episode")
    title: Mapped[str] = mapped_column(String(300))
    body: Mapped[str] = mapped_column(String(500))
    season: Mapped[int | None] = mapped_column(Integer, nullable=True)
    episode: Mapped[int | None] = mapped_column(Integer, nullable=True)
    read: Mapped[bool] = mapped_column(Boolean, default=False)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class LegalNotice(Base):
    """That an account was told about a change of the legal texts dated
    ``document_date`` (see legal_notices.py): one row per account and date,
    so a run that stops half-way or runs again never tells anyone twice.

    BCNF: the key is ``(user_id, document_date)``; every other column is a
    fact about that one notice. ``applies_on`` is stored, not derived: it is
    the date the account was told, which must not move if the rule changes.
    """

    __tablename__ = "legal_notices"

    user_id: Mapped[int] = mapped_column(ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
    document_date: Mapped[date] = mapped_column(Date, primary_key=True)
    applies_on: Mapped[date] = mapped_column(Date)
    # the in-app notification; None for a banned account, which gets only the e-mail
    notified_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # None until the e-mail went out (an unconfirmed address waits; a failure is retried next run)
    emailed_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)


class CommentLike(Base):
    """A user's reaction to a comment: +1 (like) or -1 (dislike). One row per
    (comment, user) — reacting the other way flips this row's value rather
    than adding a second one, so a user can never both like and dislike the
    same comment.
    """

    __tablename__ = "comment_likes"
    __table_args__ = (
        UniqueConstraint("comment_id", "user_id", name="uq_comment_like"),
        CheckConstraint("value IN (-1, 1)", name="ck_comment_like_value"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    comment_id: Mapped[int] = mapped_column(ForeignKey("comments.id"))
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    value: Mapped[int] = mapped_column(Integer, default=1)

    comment: Mapped[Comment] = relationship(back_populates="likes")
    # the reacting account: a banned one's reaction is left out of the counts
    user: Mapped[User] = relationship()


class CommentReport(Base):
    """A user flagging a comment for moderator attention. One row per
    (comment, reporter) — repeat reports are no-ops. Reports are surfaced in
    the admin comment manager, which is where the flagged comment gets
    deleted (or the report ignored).
    """

    __tablename__ = "comment_reports"
    __table_args__ = (UniqueConstraint("comment_id", "user_id", name="uq_comment_report"),)

    id: Mapped[int] = mapped_column(primary_key=True)
    comment_id: Mapped[int] = mapped_column(ForeignKey("comments.id"))
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"), index=True)
    reason: Mapped[str] = mapped_column(String(500), default="")
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)

    comment: Mapped[Comment] = relationship(back_populates="reports")


class ImportJob(Base):
    """Durable marker for a user's last outcome from a given import origin
    (routers/imports.py's registry — TV Time, a Renar export, and whatever
    gets added later, e.g. Letterboxd).

    Each importer keeps live progress in its own in-memory dict, which
    doesn't survive a server restart — without this row, a restart mid-import
    silently looks identical to "never run" to the status endpoint, and the
    frontend reports a false "Import complete ✓". Written only at job start
    and at completion/failure (not per progress tick), so a status poll that
    finds no in-memory entry can still tell "interrupted" apart from "never
    ran" from this row's `finished` flag.

    Keyed by (user_id, kind) rather than user_id alone: an account can have
    a past import from more than one origin (e.g. migrated from TV Time,
    later also restored a Renar export), and each origin's outcome/summary
    shape is independent of the others'.
    """

    __tablename__ = "import_jobs"

    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"), primary_key=True)
    kind: Mapped[str] = mapped_column(String(30), primary_key=True)
    finished: Mapped[bool] = mapped_column(Boolean, default=False)
    error: Mapped[str | None] = mapped_column(Text, nullable=True)
    summary: Mapped[dict | None] = mapped_column(JSONB, nullable=True)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow, onupdate=utcnow)


class ExportJob(Base):
    """Durable marker for a user's personal-data export (GDPR Art. 20 — the
    right to data portability). Every user can request one regardless of
    premium status — `is_premium` only feeds the worker's priority queue
    (see users/export_queue.py) — premium requests are dequeued first
    because they're paying for compute priority, never as a way to withhold
    the export itself, which stays free and available to everyone.

    Same shape as ImportJob and for the same reason: routers/export.py keeps
    live progress in an in-memory dict that doesn't survive a restart, so a
    status poll after one needs this row to tell "queued job got dropped by
    the restart" apart from "never requested". The finished export file
    itself lives on disk (users/export.py::export_path), not in this row.

    `queued_at` is bumped on every request, not just the first — it's the
    "last requested" timestamp, not a creation timestamp. `completed_at` is
    set only on a successful finish and drives both the request cooldown and
    the ready-export expiry (see users/export.py::is_export_expired and
    migration 275461ed120c); it stays None while queued/processing/failed.
    """

    __tablename__ = "export_jobs"

    user_id: Mapped[int] = mapped_column(ForeignKey("users.id"), primary_key=True)
    queued_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utcnow)
    finished: Mapped[bool] = mapped_column(Boolean, default=False)
    error: Mapped[str | None] = mapped_column(Text, nullable=True)
    completed_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)


# Alembic migrations are the source of truth for real deployments, but tests
# build the schema straight from Base.metadata.create_all() and never run
# migrations (see tests/conftest.py) — so a trigger created only via a
# migration's op.execute() would silently never exist there. Registering the
# same DDL here, against LibraryEntry's own table "after_create" event, makes
# create_all() create it too. Attached to LibraryEntry (media_items) rather
# than Base.metadata itself: a metadata-level DDL event fires once for the
# whole create_all() call, before any individual table is actually created
# (confirmed empirically — it is NOT "after all tables", despite the name),
# so DDL referencing table names must instead hang off a table that's
# guaranteed to be created last among the ones it touches. media_items has FK
# columns to users and titles, so SQLAlchemy's dependency sort always creates
# both of those first — by the time this fires, all three exist.
event.listen(LibraryEntry.__table__, "after_create", DDL(WATCH_MINUTES_TRIGGER_SQL))

# app_counters has no FK to users (it's a singleton counter row, not a
# per-user fact), so there's no natural dependency SQLAlchemy's creation-order
# sort would pick up on its own — add_is_dependent_on declares one explicitly,
# the same tool SQLAlchemy provides for exactly this "must be created after,
# but there's no real foreign key" case. That guarantees users exists by the
# time app_counters' own after_create fires, so the trigger DDL below (which
# references both tables) is safe.
AppCounters.__table__.add_is_dependent_on(User.__table__)
event.listen(AppCounters.__table__, "after_create", DDL(USER_COUNT_TRIGGER_SQL))

# RATING_AGGREGATES_TRIGGER_SQL's DDL touches four tables: titles,
# media_items, episode_watches and episode_rating_aggregates. The first
# three are already ordered by SQLAlchemy's own FK-dependency sort (titles
# -> media_items -> episode_watches), but episode_rating_aggregates has no
# FK from episode_watches (see its own docstring) to hang that ordering off
# of — add_is_dependent_on declares it explicitly, same tool used for
# app_counters above, so this DDL is safe wherever it's attached.
EpisodeWatch.__table__.add_is_dependent_on(EpisodeRatingAggregate.__table__)
event.listen(EpisodeWatch.__table__, "after_create", DDL(RATING_AGGREGATES_TRIGGER_SQL))

# status_changes (item 58): the trigger writes into the table, so it hangs off
# that table's own after_create, which runs after media_items exists.
event.listen(StatusChange.__table__, "after_create", DDL(STATUS_HISTORY_TRIGGER_SQL))

# Item 63: the per-episode runtime corrections of the watch-time total. Their triggers touch
# episodes, titles and media_items too, so they hang off episode_watches, created after all of them.
EpisodeWatch.__table__.add_is_dependent_on(Episode.__table__)
event.listen(EpisodeWatch.__table__, "after_create", DDL(WATCH_CORRECTIONS_TRIGGER_SQL))
