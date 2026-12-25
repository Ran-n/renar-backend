#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 16:28:09.173647
Revised: 2026/12/25 18:28:59.741902

What the Python server's code makes of titles' names, ids and picture addresses: contract/vectors/titles.json, for the
tests of ``crates/model/titles``.
"""

_ISBNS = [
    "9781000000030", "978-1-000000-01-6", "9781000000017", "0-306-40615-2", "0306406152", "0306406153", "080442957X",
    "0 8044 2957 x", "979-10-90636-07-1", "9771234567003", "not-an-isbn", "", "978030640615", "97803064061577",
    "X80442957X", "٩٧٨١٠٠٠٠٠٠٠٣٠",
]  # fmt: skip
_TITLES = ["  Amber Tide ", "STRASSE", "Straße", "İstanbul", "ΣΊΣΥΦΟΣ", "\x1cA\x85", "ß" * 200, "ﬁn", ""]
_LIBRARY_IDS = ["OL45883W", "OL34184A", "OL7353617M", "OL0W", "OL045W", "ol1W", "OLW", "OL1W "]
_FILES = ["/abc.jpg", "/a-b_C.webp", "abc.jpg", "/a/b.jpg", "/é.jpg", "/.jpg", "/a.gif", f"/{'x' * 201}.png", "/a.jpeg"]
_ARTWORK = ["L2FiYy5qcGc", "L2FiYy5qcGd", "no-such-artwork", "", "L2FiYy5qcGc=", "x" * 301, "L2EvYi5qcGc", "L"]
_ADDRESSES = [
    "https://image.tmdb.org/t/p/w500/abc.jpg", "https://image.tmdb.org/t/p/abc.jpg", "https://image.tmdb.org/t/p",
    "https://image.tmdb.org/t/p/w500/a/b.jpg", "https://image.tmdb.org.example.org/t/p/w500/abc.jpg",
    "https://artworks.thetvdb.com/x/y.jpg", "https://artworks.thetvdb.com/", "https://artworks.thetvdb.com/a b",
    f"https://artworks.thetvdb.com/{'x' * 230}", "https://covers.openlibrary.org/b/id/1-M.jpg",
    "/books/cover/12?size=M",
    "/books/cover/012?size=M", "/books/cover/12?size=X", "/images/covers/12?size=w342", "/images/covers/12?size=w3",
    "/images/covers/12?size=original", "https://example.org/a.jpg", "",
]  # fmt: skip
_NAMES = [
    "Shogun 1980", "Shogun (1980)", "Shogun", "1984", "A 1984", "Blade2049", "(1980)", " Ab  2001 ", "X (2001",
    "Año 1850", "Ñu 1999)", "ドラゴンボール超スーパー ヒーロー", "進撃の 巨人 2013", "Nine Hundred Autumns", "",
]  # fmt: skip
# Two names each, with a bar between.
_PAIRS = [
    "O Corpo Oberto|O Corpo Aberto", "طعم كيلاس|طعم گيلاس", "|", "abcd|bcde", "Straße| STRASSE ", "qabxcd|abycdf",
    "private Thread|private volatile", "The Amber Tide|", f"{'ab' * 150}xyz|xyz{'ab' * 140}",
    f"{'a' * 50}{'b' * 100}{'cdefghijk' * 10}|{'b' * 100}{'a' * 60}{'cdefghijk' * 9}",
]  # fmt: skip


def _place(address: str) -> list | None:
    from fastapi import HTTPException

    from renar_backend.routers._picture_sources import _stored_picture

    try:
        found = _stored_picture(address, "original")
    except HTTPException:
        return None
    if found.store == "openlibrary":
        return ["cover", int(found.key.split("-")[0])]
    return [found.store, found.key.removeprefix("original")]


def cases() -> dict[str, list]:
    """Name of a rule -> each text given and what it gives."""
    from renar_backend import image_urls
    from renar_backend.catalog import isbn, titles
    from renar_backend.openlibrary import ids
    from renar_backend.schemas.common import is_shared_poster
    from renar_backend.users import tvtime_import

    kinds = (ids.WORK_ID, ids.AUTHOR_ID, ids.EDITION_ID)
    return {
        "isbns": [[text, [isbn.normalize_isbn(text), isbn.clean_isbn10(text)]] for text in _ISBNS],
        "keys": [[text, titles.title_key_of(text)] for text in _TITLES],
        "library_ids": [[text, [kind.fullmatch(text) is not None for kind in kinds]] for text in _LIBRARY_IDS],
        "years": [[name, tvtime_import._split_trailing_year(name)] for name in _NAMES],
        "spaces": [[name, tvtime_import._cjk_space_stripped(name)] for name in _NAMES],
        "alike": [[pair, tvtime_import._fuzzy_ratio(*pair.split("|"))] for pair in _PAIRS],
        "files": [[path, image_urls.artwork_id_for(path)] for path in _FILES],
        "artwork": [[text, image_urls.artwork_path_of(text)] for text in _ARTWORK],
        "addresses": [
            [text, [_place(text), is_shared_poster(text), image_urls.artwork_id_of_source(text)]] for text in _ADDRESSES
        ],
    }
