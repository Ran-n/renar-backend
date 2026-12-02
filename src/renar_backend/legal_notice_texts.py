#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:57:51.004977
Revised: 2026/12/01 10:28:39.993568

Wording of the notice that the Terms of Service and the Privacy Policy
changed, in every app language (the languages of renar-frontend's
i18n/translations.py: English, Galician, Portuguese, Spanish and
Esperanto). English is the fallback for any other code.

Keys: ``subject`` (the e-mail), ``title`` (the in-app notification),
``what`` (what changed, one sentence), ``applies`` (from when, with
``{date}``), ``links`` (with ``{terms}`` and ``{privacy}``), ``disagree``,
``hello`` (with ``{username}``) and ``signature`` (e-mail only). ``months``
names the months for the date.

Over the 200-line review size on purpose: it is data only, one table per
language, and every wording change touches all of them together.
"""

from datetime import date

TERMS_URL = "https://renar.app/terms/"
PRIVACY_URL = "https://renar.app/privacy/"

EN = {
    "subject": "Renar: our Terms of Service and Privacy Policy have changed",
    "title": "Our Terms and Privacy Policy have changed",
    "hello": "Hello {username},",
    "what": (
        "On 23 November 2026 we published new Terms of Service and a new Privacy Policy. They set out who "
        "provides Renar, the rules for what you post, how moderation, reports and complaints work, what data "
        "we keep and for how long, and your rights over it."
    ),
    "applies": "They apply to your account from {date}.",
    "links": "Terms of Service: {terms}\nPrivacy Policy: {privacy}",
    "disagree": "If you don't agree, you can delete your account before then, in the app's Settings.",
    "signature": "The Renar team",
    "months": (
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ),
    "date": "{day} {month} {year}",
}

GL = {
    "subject": "Renar: cambiaron os nosos Termos do servizo e a Política de privacidade",
    "title": "Cambiaron os nosos Termos e a Política de privacidade",
    "hello": "Ola, {username}:",
    "what": (
        "O 23 de novembro de 2026 publicamos uns novos Termos do servizo e unha nova Política de privacidade. "
        "Explican quen ofrece Renar, as normas sobre o que publicas, como funcionan a moderación, as denuncias "
        "e as reclamacións, que datos gardamos e durante canto tempo, e os teus dereitos sobre eles."
    ),
    "applies": "Aplícanse á túa conta desde o {date}.",
    "links": "Termos do servizo: {terms}\nPolítica de privacidade: {privacy}",
    "disagree": "Se non estás de acordo, podes eliminar a túa conta antes desa data, nos Axustes da app.",
    "signature": "O equipo de Renar",
    "months": (
        "xaneiro",
        "febreiro",
        "marzo",
        "abril",
        "maio",
        "xuño",
        "xullo",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "decembro",
    ),
    "date": "{day} de {month} de {year}",
}

PT = {
    "subject": "Renar: os nossos Termos de Serviço e a Política de Privacidade mudaram",
    "title": "Os nossos Termos e a Política de Privacidade mudaram",
    "hello": "Olá {username},",
    "what": (
        "A 23 de novembro de 2026 publicámos novos Termos de Serviço e uma nova Política de Privacidade. "
        "Explicam quem disponibiliza o Renar, as regras para o que publicas, como funcionam a moderação, as "
        "denúncias e as reclamações, que dados guardamos e durante quanto tempo, e os teus direitos sobre eles."
    ),
    "applies": "Aplicam-se à tua conta a partir de {date}.",
    "links": "Termos de Serviço: {terms}\nPolítica de Privacidade: {privacy}",
    "disagree": "Se não concordares, podes eliminar a tua conta antes dessa data, nas Definições da app.",
    "signature": "A equipa do Renar",
    "months": (
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ),
    "date": "{day} de {month} de {year}",
}

ES = {
    "subject": "Renar: han cambiado nuestros Términos del servicio y la Política de privacidad",
    "title": "Han cambiado nuestros Términos y la Política de privacidad",
    "hello": "Hola, {username}:",
    "what": (
        "El 23 de noviembre de 2026 publicamos unos nuevos Términos del servicio y una nueva Política de "
        "privacidad. Explican quién ofrece Renar, las normas sobre lo que publicas, cómo funcionan la "
        "moderación, las denuncias y las reclamaciones, qué datos guardamos y durante cuánto tiempo, y tus "
        "derechos sobre ellos."
    ),
    "applies": "Se aplican a tu cuenta desde el {date}.",
    "links": "Términos del servicio: {terms}\nPolítica de privacidad: {privacy}",
    "disagree": "Si no estás de acuerdo, puedes eliminar tu cuenta antes de esa fecha, en los Ajustes de la app.",
    "signature": "El equipo de Renar",
    "months": (
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ),
    "date": "{day} de {month} de {year}",
}

EO = {
    "subject": "Renar: niaj Servaj Kondiĉoj kaj Privateca Politiko ŝanĝiĝis",
    "title": "Niaj Kondiĉoj kaj Privateca Politiko ŝanĝiĝis",
    "hello": "Saluton, {username},",
    "what": (
        "La 23-an de novembro 2026 ni publikigis novajn Servajn Kondiĉojn kaj novan Privatecan Politikon. Ili "
        "klarigas, kiu provizas Renar, la regulojn pri tio, kion vi afiŝas, kiel funkcias moderigado, raportoj "
        "kaj plendoj, kiujn datumojn ni konservas kaj kiom longe, kaj viajn rajtojn pri ili."
    ),
    "applies": "Ili validas por via konto ekde la {date}.",
    "links": "Servaj Kondiĉoj: {terms}\nPrivateca Politiko: {privacy}",
    "disagree": "Se vi ne konsentas, vi povas forigi vian konton antaŭ tiam, en la Agordoj de la aplikaĵo.",
    "signature": "La teamo de Renar",
    "months": (
        "januaro",
        "februaro",
        "marto",
        "aprilo",
        "majo",
        "junio",
        "julio",
        "aŭgusto",
        "septembro",
        "oktobro",
        "novembro",
        "decembro",
    ),
    "date": "{day}-a de {month} {year}",
}

TEXTS = {"en": EN, "gl": GL, "pt": PT, "es": ES, "eo": EO}


def text_for(language: str | None) -> dict:
    """The wording in ``language``, English for any other code."""
    return TEXTS.get((language or "en").split("-")[0].lower(), EN)


def format_date(t: dict, day: date) -> str:
    return t["date"].format(day=day.day, month=t["months"][day.month - 1], year=day.year)
