#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:14.560889
Revised: 2026/12/25 19:50:20.578970
"""

# File-size reason: one cohesive unit for now; splitting it is tracked as B29.

import html
import logging
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass

from fastapi import APIRouter, BackgroundTasks, Depends, Form, HTTPException, Query, Request, Response, status
from fastapi.responses import HTMLResponse, PlainTextResponse
from fastapi.security import OAuth2PasswordRequestForm
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..config import settings
from ..constants import USERNAME_NO_AT, USERNAME_TAKEN
from ..database import constraint_failure, get_db, is_unique_violation
from ..events import publish as publish_event
from ..media.image_service import gc_image, image_row_for
from ..media.image_utils import AVATAR_MAX, BACKGROUND_MAX, decode_b64_image, normalize_jpeg
from ..models import EmailConfirmationCode, InviteCode, SiteSettings, User, utcnow
from ..schemas import (
    ChangeUnconfirmedEmailRequest,
    ChangeUnconfirmedEmailResult,
    ChangeUnconfirmedEmailSessionRequest,
    ConfirmEmailRequest,
    ConfirmEmailResult,
    ConfirmEmailSessionRequest,
    PasswordChange,
    ProfileUpdate,
    RegistrationStatus,
    ResendConfirmationRequest,
    Token,
    TurnstileSession,
    TurnstileTokenStatus,
    UserCreate,
    UsernameAvailability,
    UserOut,
)
from ..site_settings import get_site_settings
from ..social.reviewers import is_whitelisted_reviewer
from ..users import accounts, admin_devices, authenticator, registration, sign_in, testers
from ..users.admin_accounts import AdminAccountError
from ..users.auth import create_access_token, get_current_user, hash_password
from ..users.credentials import (
    MISTYPED_CURRENT_DETAIL,
    authenticate,
    lock_unchanged,
    normalize_email,
    require_current_password,
    username_on_cooldown,
)
from ..users.email_confirmation import cancel_email_change, claim_code, claim_send_slot, create_and_send_code
from ..users.premium import PREMIUM_PROFILE_CHOICES, premium_active
from ..users.proxy_networks import is_loopback
from ..users.security import client_ip
from ..users.turnstile import (
    MAX_TURNSTILE_TOKEN_LENGTH,
    TurnstileNotConfigured,
    clear_widget_session,
    get_widget_token,
    new_widget_session,
    set_widget_token,
    standalone_widget_html,
    verify_turnstile,
    widget_html,
    widget_session_exists,
)
from ..users.username_key import username_key, username_problem

_log = logging.getLogger(__name__)


_USERNAME_INDEXES = ("ix_users_username", "ix_users_username_key")
_EMAIL_INDEX = ("ix_users_email",)


@contextmanager
def _conflict_as_409(db: Session, detail: str, constraints: tuple[str, ...]) -> Iterator[None]:
    """A unique value another request committed after our own check passed
    answers 409 like the check itself, not 500. Only a duplicate on one of
    `constraints` counts: any other constraint failure is logged and re-raised,
    never reported as a taken name."""
    try:
        yield
    except IntegrityError as exc:
        db.rollback()
        if not any(is_unique_violation(exc, name) for name in constraints):
            _log.error("a database constraint that is not a duplicate failed: %s", constraint_failure(exc))
            raise
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail=detail) from None


router = APIRouter(prefix="/auth", tags=["auth"])


@router.get("/username-available", response_model=UsernameAvailability)
def username_available(response: Response, username: str = Query(), db: Session = Depends(get_db)):
    """Unauthenticated: the signup screen asks as the name is typed. The same
    rule as the register route (users/registration.py), and its own per-IP
    limit in the guard (users/security.py), apart from the sign-in budget."""
    response.headers["Cache-Control"] = "no-store"
    result = registration.username_availability(username, db)
    _log.debug("username check answered %s", result.reason or "free")  # never the typed name
    return result


@router.get("/registration-status", response_model=RegistrationStatus)
def registration_status(request: Request, response: Response, db: Session = Depends(get_db)):
    """Unauthenticated: lets the signup screen decide whether to render an
    invite-code field, and whether/with which site key to render the
    Turnstile widget, before the user ever submits the form.

    no-store: an admin flipping the Turnstile toggle off must reflect on the
    very next app launch, not whenever some carrier/ISP transparent proxy
    along the way decides its unmarked cache entry has expired — this
    response has none of the validators (ETag/Last-Modified) that would
    make a conditional revalidation possible anyway, so a cache can only
    ever serve it stale, never for free."""
    response.headers["Cache-Control"] = "no-store"
    ss = get_site_settings(db)
    site_key = settings.turnstile_site_key_for(request.url.hostname, _turnstile_dev_hostnames(request, ss))
    return RegistrationStatus(
        registration_open=ss.registration_open,
        invite_only=ss.invite_only,
        turnstile_site_key=(site_key or None) if ss.turnstile_enabled else None,
        email_confirmation_enabled=ss.email_confirmation_enabled,
    )


@router.post("/turnstile-session", response_model=TurnstileSession)
def turnstile_session(request: Request, response: Response, db: Session = Depends(get_db)):
    """Unauthenticated: one-time session for the register screen's Turnstile
    widget (see users/turnstile.py's module docstring for why this lives on
    the backend rather than the frontend). 404 if Turnstile isn't currently
    configured/enabled, matching registration_status's own turnstile_site_key
    — a client that saw a null site key there has no reason to call this."""
    response.headers["Cache-Control"] = "no-store"
    ss = get_site_settings(db)
    site_key = settings.turnstile_site_key_for(request.url.hostname, _turnstile_dev_hostnames(request, ss))
    if not ss.turnstile_enabled or not site_key:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Turnstile is not configured")
    return TurnstileSession(session_id=new_widget_session(db), site_key=site_key)


@dataclass(frozen=True)
class _WidgetQuery:
    theme: str
    standalone: bool


def _widget_query(theme: str = "dark", standalone: bool = False) -> _WidgetQuery:
    return _WidgetQuery(theme, standalone)


@router.get("/turnstile-widget/{session_id}", response_class=HTMLResponse, include_in_schema=False)
def turnstile_widget(
    request: Request,
    session_id: str,
    query: _WidgetQuery = Depends(_widget_query),
    db: Session = Depends(get_db),
):
    if not widget_session_exists(db, session_id):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Session expired — reload the register page")
    ss = get_site_settings(db)
    site_key = settings.turnstile_site_key_for(request.url.hostname, _turnstile_dev_hostnames(request, ss))
    if not ss.turnstile_enabled or not site_key:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Turnstile is not configured")
    render = standalone_widget_html if query.standalone else widget_html
    return HTMLResponse(render(site_key, session_id, query.theme), headers=_NO_STORE)


_NO_STORE = {"Cache-Control": "no-store"}


@router.post("/turnstile-callback/{session_id}", response_class=PlainTextResponse, include_in_schema=False)
def turnstile_callback(
    session_id: str,
    response: Response,
    token: str = Query(max_length=MAX_TURNSTILE_TOKEN_LENGTH),
    db: Session = Depends(get_db),
):
    response.headers["Cache-Control"] = "no-store"
    if not set_widget_token(db, session_id, token):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Session expired")
    return "ok"


@router.get("/turnstile-token/{session_id}", response_model=TurnstileTokenStatus)
def turnstile_token(session_id: str, response: Response, db: Session = Depends(get_db)):
    """Polled by the register screen (see turnstile_field.py's _poll_for_token)
    until the widget's callback reports a resolved token. no-store matters
    even more here than on registration_status: a cache serving a stale
    {"token": null} would make the poll loop wait out its full timeout and
    never see a token that already resolved."""
    response.headers["Cache-Control"] = "no-store"
    token = get_widget_token(db, session_id)
    if token:
        clear_widget_session(db, session_id)
    return TurnstileTokenStatus(token=token)


_IDENTITY_TAKEN = "Username or email already taken"


def _rejected(status_code: int, detail: str) -> HTTPException:
    """A refused registration, logged without what the visitor typed."""
    _log.info("registration rejected: %s", detail)
    return HTTPException(status_code=status_code, detail=detail)


_LOOPBACK_NAMES = frozenset({"localhost", "127.0.0.1", "::1"})


def _is_local_request(request: Request) -> bool:
    """A request to this machine, from this machine: a local dev setup. Both
    sides are checked because the Host header is the client's to write; the
    socket peer isn't. Through Cloudflare the Host is always the public name,
    and on the direct port the peer is the remote address."""
    peer = request.client.host if request.client else ""
    return request.url.hostname in _LOOPBACK_NAMES and is_loopback(peer)


def _turnstile_dev_hostnames(request: Request, ss: SiteSettings) -> list[str]:
    """The host names that get the dev key pair: none unless the caller is this
    machine too, since the Host header is the caller's to write."""
    peer = request.client.host if request.client else ""
    return ss.turnstile_dev_hostnames if is_loopback(peer) else []


def _turnstile_secret(request: Request, ss: SiteSettings) -> str | None:
    """The secret to check the token with; None skips the check. An empty
    string makes verify_turnstile refuse (503), except on a local dev setup,
    which has no Turnstile keys and skips the check with a warning."""
    if not ss.turnstile_enabled:
        return None
    secret = settings.turnstile_secret_key_for(request.url.hostname, _turnstile_dev_hostnames(request, ss))
    if not secret and _is_local_request(request):
        _log.warning("Turnstile has no secret key; skipping the check for a local request")
        return None
    return secret


def _require_registration_allowed(data: UserCreate, request: Request, ss: SiteSettings) -> None:
    if not ss.registration_open:
        raise _rejected(status.HTTP_403_FORBIDDEN, "Registration is currently closed")
    if not data.accepts_terms:
        raise _rejected(status.HTTP_422_UNPROCESSABLE_CONTENT, "You must accept the Terms of Service")
    secret_key = _turnstile_secret(request, ss)
    try:
        verified = verify_turnstile(data.turnstile_token, client_ip(request), secret_key=secret_key)
    except TurnstileNotConfigured as exc:
        raise HTTPException(status_code=status.HTTP_503_SERVICE_UNAVAILABLE, detail=str(exc)) from exc
    if not verified:
        raise _rejected(status.HTTP_400_BAD_REQUEST, "Human verification failed — please try again")


def _locked_invite(code: str | None, db: Session) -> InviteCode:
    """The invite to spend, locked: a single-use code hit by two concurrent
    registrations must not both pass the uses < max_uses check — the lock
    serializes them so the second one sees the first's increment."""
    if not code:
        raise _rejected(status.HTTP_400_BAD_REQUEST, "An invite code is required to register")
    invite = db.query(InviteCode).filter(InviteCode.code == code).with_for_update().first()
    if invite is None or invite.revoked:
        raise _rejected(status.HTTP_400_BAD_REQUEST, "Invalid invite code")
    if invite.expires_at is not None and invite.expires_at <= utcnow():
        raise _rejected(status.HTTP_400_BAD_REQUEST, "Invite code has expired")
    if invite.max_uses is not None and invite.uses >= invite.max_uses:
        raise _rejected(status.HTTP_400_BAD_REQUEST, "Invite code has been fully used")
    return invite


def _require_identity_free(username: str, email: str, db: Session) -> None:
    if registration.identity_taken(username, email, db):
        raise _rejected(status.HTTP_409_CONFLICT, _IDENTITY_TAKEN)


@router.post("/register", response_model=UserOut, status_code=status.HTTP_201_CREATED)
def register(data: UserCreate, request: Request, background_tasks: BackgroundTasks, db: Session = Depends(get_db)):
    ss = get_site_settings(db)
    _require_registration_allowed(data, request, ss)
    invite = _locked_invite(data.invite_code, db) if ss.invite_only else None
    _require_identity_free(data.username, data.email, db)
    user = registration.new_user(data.username, data.email, data.password)
    user.terms_accepted_at = utcnow()
    if not ss.email_confirmation_enabled:
        # Feature disabled: skip the confirmation step entirely rather than
        # creating an account that can never be gated on it (see
        # SiteSettings.email_confirmation_enabled's docstring in models.py).
        registration.skip_email_confirmation(user)
    db.add(user)
    if invite is not None:
        invite.uses += 1
        invite.last_used_at = utcnow()
    with _conflict_as_409(db, _IDENTITY_TAKEN, registration.IDENTITY_INDEXES):
        db.commit()
    db.refresh(user)
    _log.info("new user registered: id=%s invite id=%s", user.id, invite.id if invite is not None else None)
    if ss.email_confirmation_enabled:
        create_and_send_code(db, user, "register", background_tasks=background_tasks)
    return user


@router.post(
    "/login",
    response_model=Token,
    responses={401: {"description": "code_required, with a challenge"}, 403: {"description": "a refusal"}},
)
def login(request: Request, form: OAuth2PasswordRequestForm = Depends(), db: Session = Depends(get_db)):
    """The password step (form.username is a username or an e-mail address):
    a token, or a challenge for the step still missing (users/sign_in.py)."""
    user = authenticate(form.username, form.password, client_ip(request), db=db)
    result = sign_in.after_password(user, db)
    return Token(access_token=result) if isinstance(result, str) else result


def _confirm_registration(user: User, db: Session) -> ConfirmEmailResult:
    user.email_confirmed = True
    # A bypassed account voluntarily completing the real flow (see
    # _resend_confirmation) graduates to a genuine confirmation —
    # nothing was obligatory here, but once they've done it for real
    # the "never verified" caveat no longer applies.
    user.email_confirmation_bypassed = False
    testers.claim(db, user)
    db.commit()
    return ConfirmEmailResult(status="confirmed")


def _complete_email_change(user: User, db: Session) -> ConfirmEmailResult:
    """The new address just proved ownership: swap it in. Another account may
    have registered it meanwhile, and then this change can never complete, so
    it is cancelled rather than left to fail on every code."""
    try:
        with db.begin_nested():
            user.email = user.pending_email
            user.pending_email = None
            user.email_confirmed = True
            user.email_confirmation_bypassed = False  # this address was proved, not waved through
    except IntegrityError as exc:
        if not any(is_unique_violation(exc, name) for name in _EMAIL_INDEX):
            _log.error(
                "the e-mail change failed on a database constraint that is not a duplicate: %s", constraint_failure(exc)
            )
            raise
        db.refresh(user)
        cancel_email_change(db, user)
        db.commit()
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="Email already taken") from None
    testers.claim(db, user)
    db.commit()
    return ConfirmEmailResult(status="confirmed")


def _confirm_email_code(user: User, code: str, db: Session, *, background_tasks: BackgroundTasks) -> ConfirmEmailResult:
    # Every request of the account's own that sets its address or mails a code takes this lock first (as in
    # _change_unconfirmed_email, _resend_confirmation and update_profile), so a code only ever confirms the
    # address it was mailed to.
    lock_unchanged(user, db)
    purpose = claim_code(db, user, code).purpose
    if purpose == "register":
        return _confirm_registration(user, db)
    if purpose == "change_authorize":
        # the OLD address approved the change — not done yet: the NEW
        # (pending) address still has to prove ownership of itself.
        create_and_send_code(db, user, "change_confirm", background_tasks=background_tasks)
        return ConfirmEmailResult(status="change_pending_new_email")
    if purpose == "change_confirm":
        return _complete_email_change(user, db)
    db.rollback()
    _log.error("unknown email confirmation purpose %r for user id=%s — refusing to mutate", purpose, user.id)
    raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="Unknown confirmation purpose")


@router.post("/confirm-email", response_model=ConfirmEmailResult)
def confirm_email(
    data: ConfirmEmailRequest, request: Request, background_tasks: BackgroundTasks, db: Session = Depends(get_db)
):
    """Credential-based rather than bearer-token-based, as are the two other
    endpoints calling authenticate() (see ConfirmEmailRequest's docstring):
    once the login grace period expires, an unconfirmed user has no way to
    obtain a token at all, so a token-gated endpoint would lock them out of
    ever confirming. It is the sign-in's own check, so it shares its
    per-account backoff and is no second way to guess passwords."""
    user = authenticate(data.username, data.password, client_ip(request), db=db)
    return _confirm_email_code(user, data.code, db, background_tasks=background_tasks)


@router.post("/confirm-email-session", response_model=ConfirmEmailResult)
def confirm_email_session(
    data: ConfirmEmailSessionRequest,
    background_tasks: BackgroundTasks,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Same as /confirm-email but for a user who's already holding a valid
    token — the still-logged-in-but-unconfirmed case (e.g. a restored
    session), where asking for the password again would be redundant since
    the token already proves identity. Only reachable while the token is
    valid, i.e. inside the grace period; /confirm-email's credential check
    stays the only route once that expires and the token is gone."""
    return _confirm_email_code(user, data.code, db, background_tasks=background_tasks)


_EMAIL_TAKEN = "Email already taken"


def _require_email_free(email: str, db: Session) -> None:
    if db.query(User.id).filter(User.email == email).first() is not None:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail=_EMAIL_TAKEN)


def _change_unconfirmed_email(
    user: User, email: str, db: Session, *, background_tasks: BackgroundTasks
) -> ChangeUnconfirmedEmailResult:
    lock_unchanged(user, db)  # it may have been confirmed since it was read
    if user.email_confirmed or user.pending_email:
        raise HTTPException(
            status_code=status.HTTP_400_BAD_REQUEST,
            detail="Email already confirmed — use the profile email-change flow instead",
        )

    new_email = normalize_email(email)
    if new_email != user.email:
        _require_email_free(new_email, db)
    claim_send_slot(user.id)
    user.email = new_email
    with _conflict_as_409(db, _EMAIL_TAKEN, _EMAIL_INDEX):
        db.flush()
    create_and_send_code(db, user, "register", background_tasks=background_tasks)
    return ChangeUnconfirmedEmailResult(email=user.email)


@router.post("/change-unconfirmed-email", response_model=ChangeUnconfirmedEmailResult)
def change_unconfirmed_email(
    data: ChangeUnconfirmedEmailRequest,
    request: Request,
    background_tasks: BackgroundTasks,
    db: Session = Depends(get_db),
):
    """Fix a typo'd registration email before ever confirming — a direct
    rewrite of `user.email`, not the two-step change_authorize/change_confirm
    dance `update_profile` uses for an already-confirmed account. That's
    deliberate, not a shortcut: the two-step flow exists to stop an attacker
    who's obtained a password from silently redirecting a real account's
    email, by requiring the CURRENT (real, reachable) address to approve the
    change first. Pre-first-confirmation there's no current reachable
    address to protect — the whole point of this endpoint is that the one on
    file might be wrong — so that protection doesn't apply yet.

    Only reachable in that exact window: rejects once the account has ever
    completed a confirmation (`email_confirmed`) or has a change already in
    flight (`pending_email` set) — both cases must go through the two-step
    flow instead."""
    ip = client_ip(request)
    user = authenticate(data.username, data.password, ip, db=db)
    # The password alone mustn't rewrite the address of an account with an
    # authenticator: its code is asked too, as the web deletion form does.
    # No code at all is asked for, not counted: the app can't know beforehand
    # that the account has one, so its first try mustn't cost a guess.
    if authenticator.is_enabled(db, user.id):
        if not data.code:
            raise HTTPException(status_code=status.HTTP_401_UNAUTHORIZED, detail=sign_in.CODE_REQUIRED)
        sign_in.require_code(db, user, sign_in.CodeAttempt(data.code, ip, refused_status=401))
    return _change_unconfirmed_email(user, data.email, db, background_tasks=background_tasks)


@router.post("/change-unconfirmed-email-session", response_model=ChangeUnconfirmedEmailResult)
def change_unconfirmed_email_session(
    data: ChangeUnconfirmedEmailSessionRequest,
    background_tasks: BackgroundTasks,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Same as /change-unconfirmed-email but for a user who's already holding
    a valid token — the still-logged-in-but-unconfirmed case (e.g. a restored
    session), where asking for the password again would be redundant since
    the token already proves identity. Only reachable while the token is
    valid, i.e. inside the grace period; /change-unconfirmed-email's
    credential check stays the only route once that expires and the token is
    gone."""
    return _change_unconfirmed_email(user, data.email, db, background_tasks=background_tasks)


def _resend_confirmation(user: User, db: Session, background_tasks: BackgroundTasks) -> None:
    lock_unchanged(user, db)  # the address may have changed since it was read
    # A bypassed account (registered while confirmation wasn't required) is
    # already `email_confirmed`, but never proved ownership for real — let it
    # through so the profile's optional "verify your email" action has
    # something to call. Only a genuinely-confirmed account is rejected here.
    if user.email_confirmed and not user.email_confirmation_bypassed and not user.pending_email:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail="Email already confirmed")

    claim_send_slot(user.id)
    if user.pending_email:
        latest = (
            db.query(EmailConfirmationCode)
            .filter(EmailConfirmationCode.user_id == user.id, EmailConfirmationCode.consumed_at.is_(None))
            .order_by(EmailConfirmationCode.created_at.desc())
            .first()
        )
        if latest and latest.purpose == "change_confirm":
            create_and_send_code(db, user, "change_confirm", background_tasks=background_tasks)
        else:
            create_and_send_code(db, user, "change_authorize", background_tasks=background_tasks)
    else:
        create_and_send_code(db, user, "register", background_tasks=background_tasks)


@router.post("/resend-confirmation", status_code=status.HTTP_204_NO_CONTENT)
def resend_confirmation(
    data: ResendConfirmationRequest, request: Request, background_tasks: BackgroundTasks, db: Session = Depends(get_db)
):
    user = authenticate(data.username, data.password, client_ip(request), db=db)
    _resend_confirmation(user, db, background_tasks)


@router.post("/resend-confirmation-session", status_code=status.HTTP_204_NO_CONTENT)
def resend_confirmation_session(
    background_tasks: BackgroundTasks,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Bearer-token variant of /resend-confirmation — see
    confirm_email_session's docstring."""
    _resend_confirmation(user, db, background_tasks)


@router.get("/me", response_model=UserOut)
def me(current_user: User = Depends(get_current_user), db: Session = Depends(get_db)):
    out = UserOut.model_validate(current_user)
    if not current_user.email_confirmed:
        grace_days = get_site_settings(db).email_confirmation_grace_days
        elapsed_days = (utcnow() - current_user.created_at).days
        out.grace_days_remaining = max(0, grace_days - elapsed_days)
    if current_user.deletion_requested_at is not None:
        deletion_grace_days = get_site_settings(db).deletion_grace_days
        elapsed_days = (utcnow() - current_user.deletion_requested_at).days
        out.deletion_grace_days_remaining = max(0, deletion_grace_days - elapsed_days)

    out.can_review = is_whitelisted_reviewer(current_user.id, db)
    out.is_reviewer = out.can_review
    return out


# Copied as given when present in the request.
_PREFERENCES = (
    "language",
    "theme",
    "show_original_titles",
    "home_hero_enabled",
    "home_on_launch",
    "home_progress_style",
    "episode_label_style",
    "has_seen_welcome",
)
# Pushed to every other open session on the account (see routers/events.py)
# so the change is picked up without waiting on a poll.
_PUSHED_FIELDS = (
    "language",
    "theme",
    "show_original_titles",
    "home_hero_enabled",
    "home_progress_style",
    "episode_label_style",
    "avatar_b64",
    "background_b64",
)


def _require_premium_choices(data: ProfileUpdate, user: User) -> None:
    if data.background_b64 and not premium_active(user, "background"):
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Premium required for background image")
    for field, free_values, feature, label in PREMIUM_PROFILE_CHOICES:
        value = getattr(data, field)
        if value is not None and value not in free_values and not premium_active(user, feature):
            raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail=f"Premium required for this {label}")


def _rename(user: User, username: str | None, db: Session) -> None:
    if not username or username == user.username:
        return
    if "@" in username:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=USERNAME_NO_AT)
    if problem := username_problem(username):
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=problem)
    # Another spelling of one's own name (bob -> Bob) is always free.
    if username_key(username) != user.username_key and (
        registration.name_taken(db, username) or username_on_cooldown(username, db)
    ):
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail=USERNAME_TAKEN)
    user.username = username
    with _conflict_as_409(db, USERNAME_TAKEN, _USERNAME_INDEXES):
        db.flush()


def _set_pending_email(user: User, data: ProfileUpdate, db: Session) -> bool:
    """Start the two-step change to another address, or cancel a pending one
    when the request is the current address and nothing else (the app's "Save
    changes" sends every field, the untouched address included). True when a
    code has to be sent: `email` itself doesn't move until the OLD address has authorized
    the change and the NEW one has proved it's reachable. The account stays
    confirmed meanwhile: its current address still is."""
    if not data.email:
        return False
    new_email = normalize_email(data.email)
    if new_email == user.email:
        if data.model_fields_set == {"email"}:
            cancel_email_change(db, user)
        return False
    _require_email_free(new_email, db)
    claim_send_slot(user.id)
    cancel_email_change(db, user)
    user.pending_email = new_email
    return True


def _replace_image(user: User, column: str, image_id: int | None, *, db: Session) -> None:
    old_id = getattr(user, column)
    if old_id == image_id:
        return
    setattr(user, column, image_id)
    db.flush()  # session has autoflush off; GC must see the new reference
    gc_image(old_id, db)


def _normalized_images(data: ProfileUpdate, db: Session) -> dict[str, bytes | None]:
    """The images to store, by column; None clears one (sent as an empty string).
    The connection goes back to the pool first: decoding can wait its turn."""
    sent = {
        "avatar_id": (data.avatar_b64, AVATAR_MAX, data.avatar_crop),
        "background_id": (data.background_b64, BACKGROUND_MAX, data.background_crop),
    }
    db.commit()  # nothing was written yet
    return {
        column: normalize_jpeg(decode_b64_image(encoded), size, crop) if encoded else None
        for column, (encoded, size, crop) in sent.items()
        if encoded is not None
    }


def _apply_images(user: User, images: dict[str, bytes | None], db: Session) -> None:
    for column, raw in images.items():
        _replace_image(user, column, image_row_for(raw, db).id if raw else None, db=db)


def _apply_preferences(user: User, data: ProfileUpdate) -> None:
    for field in _PREFERENCES:
        value = getattr(data, field)
        if value is not None:
            setattr(user, field, value)


@router.patch("/profile", response_model=UserOut)
def update_profile(
    data: ProfileUpdate,
    background_tasks: BackgroundTasks,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """All or nothing: every refusal comes before the single commit, which
    the code e-mail's own commit doubles as."""
    _require_premium_choices(data, user)
    images = _normalized_images(data, db)
    if data.email:
        lock_unchanged(user, db)  # before anything is changed on `user`: _set_pending_email reads both addresses
    _rename(user, data.username, db)
    send_code = _set_pending_email(user, data, db)
    _apply_images(user, images, db)
    _apply_preferences(user, data)
    if send_code:
        create_and_send_code(db, user, "change_authorize", background_tasks=background_tasks)
    else:
        db.commit()
    db.refresh(user)
    if any(getattr(data, field) is not None for field in _PUSHED_FIELDS):
        publish_event(user.id, "settings_changed")
    return user


@router.post("/change_password", response_model=Token)
def change_password(
    data: PasswordChange,
    request: Request,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    ip = client_ip(request)
    require_current_password(user, data.current_password, ip)
    if authenticator.is_enabled(db, user.id):
        sign_in.require_code(db, user, sign_in.CodeAttempt(data.code or "", ip))
    new_hash = hash_password(data.new_password)
    lock_unchanged(user, db, MISTYPED_CURRENT_DETAIL)
    user.password_hash = new_hash
    user.password_changed_at = utcnow()
    admin_devices.forget_all(db, user.id)  # an admin's paired phones go with the old password
    # Changing the password invalidates every token issued before this
    # moment (see get_current_user) — including the one this request was
    # authenticated with, so hand back a fresh one for the caller's own session.
    token = create_access_token(user.id)
    db.commit()
    return Token(access_token=token)


@router.delete("/me", status_code=status.HTTP_204_NO_CONTENT)
def delete_account(
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Starts the deletion grace period (see accounts.request_deletion) —
    does NOT purge immediately. The account, its token, and its data all
    stay fully usable until the account_purge periodic task removes it past
    SiteSettings.deletion_grace_days, or the user cancels (below) or simply
    logs back in (login() auto-cancels). 409 for the last admin account."""
    try:
        accounts.request_deletion(user, db)
    except AdminAccountError as exc:
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail=str(exc)) from exc


@router.post("/me/cancel-deletion", response_model=UserOut)
def cancel_account_deletion(
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    accounts.cancel_deletion(user, db)
    return UserOut.model_validate(user)


# Google Play policy requires an account-deletion request to be reachable
# *without* installing the app (a plain hosted web page), in addition to the
# in-app DELETE /auth/me above — see TODO.md's "Account-deletion page
# needs a web-reachable path" entry. This reuses the same grace-period
# deletion (accounts.request_deletion) and the same credential-check/
# rate-limit helper /confirm-email already relies on, rather than a second
# deletion path or a second brute-force surface.
_ACCOUNT_DELETION_STYLE = """
  html{height:100%;margin:0;background:#1d2021;color:#ebdbb2;
    font-family:system-ui,-apple-system,Segoe UI,sans-serif;}
  body{margin:0;min-height:100%;display:flex;align-items:center;justify-content:center;padding:2rem 1rem;}
  .card{max-width:26rem;width:100%;background:#282828;border-radius:12px;padding:1.75rem;}
  h1{font-size:1.25rem;margin:0 0 .75rem;}
  p{font-size:.9rem;line-height:1.5;color:#bdae93;}
  label{display:block;font-size:.85rem;margin:1rem 0 .3rem;}
  input{width:100%;box-sizing:border-box;padding:.55rem .65rem;border-radius:6px;
    border:1px solid #504945;background:#32302f;color:#ebdbb2;font-size:.95rem;}
  button{margin-top:1.25rem;width:100%;padding:.6rem;border:none;border-radius:6px;
    background:#fb4934;color:#1d2021;font-weight:600;font-size:.95rem;cursor:pointer;}
  .error{color:#fb4934;font-size:.85rem;margin-top:.75rem;}
  .ok{color:#b8bb26;}
"""


_DELETION_FORM = """
    <h1>Delete your Renar account</h1>
    <p>This starts the same account-deletion process as the in-app option.
    Your account enters a grace period — logging back in during that window
    cancels the deletion. After the grace period, your account and its data
    are permanently removed.</p>
    <form method="post" action="/auth/account-deletion">
      <label for="username">Username or email</label>
      <input id="username" name="username" type="text" autocomplete="username" required>
      <label for="password">Password</label>
      <input id="password" name="password" type="password" autocomplete="current-password" required>
      <label for="code">Authenticator code (if your account has one)</label>
      <input id="code" name="code" type="text" inputmode="numeric" autocomplete="one-time-code" maxlength="32">
      <button type="submit">Request account deletion</button>
    </form>"""

_DELETION_DONE = """
    <h1>Deletion requested</h1>
    <p class="ok">Your account is now in its deletion grace period. Logging
    back in before it ends cancels the deletion.</p>"""


def _account_deletion_page(error: str | None = None) -> str:
    error_html = f'<p class="error">{html.escape(error)}</p>' if error else ""
    return _deletion_document(_DELETION_FORM + error_html)


def _account_deletion_done_page() -> str:
    return _deletion_document(_DELETION_DONE)


def _deletion_document(body: str) -> str:
    return f"""<!doctype html>
<html><head><meta charset="utf-8">
<title>Renar — Delete account</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>{_ACCOUNT_DELETION_STYLE}</style></head>
<body><div class="card">{body}</div></body></html>"""


@router.get("/account-deletion", response_class=HTMLResponse, include_in_schema=False)
def account_deletion_page():
    return HTMLResponse(_account_deletion_page(), headers=_NO_STORE)


@dataclass(frozen=True)
class _DeletionForm:
    username: str
    password: str
    code: str


def _deletion_account(form: _DeletionForm, ip: str, db: Session) -> User:
    """The account the form's credentials open; for one with an authenticator
    the code too, asked only once the password is right, so the form tells
    nobody which accounts have one."""
    user = authenticate(form.username, form.password, ip, db=db)
    if authenticator.is_enabled(db, user.id):
        sign_in.require_code(db, user, sign_in.CodeAttempt(form.code, ip, refused_status=401))
    return user


def _deletion_form(username: str = Form(...), password: str = Form(...), code: str = Form("")) -> _DeletionForm:
    return _DeletionForm(username, password, code)


@router.post("/account-deletion", response_class=HTMLResponse, include_in_schema=False)
def account_deletion_submit(
    request: Request, form: _DeletionForm = Depends(_deletion_form), db: Session = Depends(get_db)
):
    try:
        user = _deletion_account(form, client_ip(request), db)
    except HTTPException as exc:
        # Same generic message regardless of bad username vs. bad password —
        # no account enumeration, matching /auth/login's own error shape.
        error = exc.detail if isinstance(exc.detail, str) else "Request failed"
        _log.info("account deletion request refused: HTTP %s", exc.status_code)
        return HTMLResponse(_account_deletion_page(error=error), headers=_NO_STORE)
    try:
        accounts.request_deletion(user, db)
    except AdminAccountError as exc:
        _log.info("account deletion not started: %s", exc)
        return HTMLResponse(_account_deletion_page(error=str(exc)), headers=_NO_STORE)
    return HTMLResponse(_account_deletion_done_page(), headers=_NO_STORE)
