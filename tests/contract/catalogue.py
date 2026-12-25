#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.284550
Revised: 2026/12/25 13:56:21.284550

The made-up films, series and books the contract is recorded with, answered in place of the outside catalogues.

The backend's test fakes (`_test_tmdb`, `_test_upstreams`, `_test_wikidata`) answer from module-level tables; this
replaces their rows, as the timing bench does (renar-frontend-rust, bench/catalog.py), so the real mapping code runs
on these answers. Nothing here is a real title, person or ISBN registrant, and nothing is fetched. The fictional
series "Larkhollow" of `_test_tmdb_series` stays: it is the one with seasons and episodes.

The server under check must be given the same outside answers (README.md, "What the other server needs").
"""

FILM = 910001  # based on the book below
PLAIN_FILM = 910002  # based on nothing
BOOK_SERIES = 910301  # the same book as a series
BOOK = "OL910W"


def _pictures(*paths: str) -> list[dict]:
    return [
        {
            "file_path": path,
            "width": 1280,
            "height": 720,
            "iso_639_1": None,
            "vote_average": 6.0,
            "vote_count": 3,
        }
        for path in paths
    ]


FILMS = {
    FILM: {
        "title": "The Amber Tide (film)",
        "original_title": "A marea ambar",
        "release_date": "2001-03-09",
        "runtime": 104,
        "overview": "An invented film made from the invented novel The Amber Tide.",
        "poster_path": "/amber-film.png",
        "backdrop_path": "/amber-film-backdrop.png",
        "genres": ["Drama", "Mystery"],
        "wikidata_id": "Q910001",
        "imdb_id": "tt9100001",
        "images": {
            "posters": _pictures("/amber-film.png", "/amber-film-alt.png"),
            "backdrops": _pictures("/amber-film-backdrop.png", "/amber-film-backdrop-alt.png"),
            "logos": [],
        },
    },
    PLAIN_FILM: {
        "title": "Winter Meridian",
        "original_title": "Winter Meridian",
        "release_date": "2011-11-18",
        "runtime": 96,
        "overview": "An invented film about a lighthouse keeper who maps the stars of one long night.",
        "poster_path": "/winter-meridian.png",
        "backdrop_path": None,
        "genres": ["Adventure"],
        "wikidata_id": "Q910002",
        "imdb_id": "tt9100002",
    },
}
SHOWS = {
    BOOK_SERIES: {
        "title": "The Amber Tide (series)",
        "original_title": "The Amber Tide (series)",
        "first_air_date": "1989-10-02",
        "episode_run_time": [48],
        "number_of_episodes": 4,
        "number_of_seasons": 1,
        "overview": "An invented series made from the invented novel The Amber Tide.",
        "poster_path": "/amber-series.png",
        "backdrop_path": None,
        "genres": ["Drama"],
        "wikidata_id": "Q910301",
        "imdb_id": "tt9100301",
    },
}
WORKS = (
    {
        "id": BOOK,
        "title": "The Amber Tide",
        "author": ("OL910A", "Fixture Author One"),
        "year": 1978,
        "pages": 320,
        "cover": 9101,
        "description": "An invented novel: a harbour town counts its tides in amber for one summer.",
        "subjects": ["Fiction", "Sea stories"],
    },
    {
        "id": "OL920W",
        "title": "Paper Harbour",
        "author": ("OL920A", "Fixture Author Two"),
        "year": 1994,
        "pages": 212,
        "cover": 9201,
        "description": "An invented novel about a mapmaker who folds a port out of letters.",
        "subjects": ["Fiction"],
    },
    {
        "id": "OL930W",
        "title": "Hollow Signal",
        "author": ("OL930A", "Fixture Author Three"),
        "year": 2008,
        "pages": 455,
        "cover": 9301,
        "description": "An invented novel: a relay station answers a call nobody sent.",
        "subjects": ["Science fiction"],
    },
)
# The ISBNs use the 978-1-000000 range with a right check digit; they name no published book.
EDITIONS = (
    {
        "id": "OL910M",
        "work": BOOK,
        "isbn13": "9781000000016",
        "pages": 336,
        "publisher": "Fixture Press",
        "date": "1999",
        "language": "eng",
        "cover": 9111,
    },
    {
        "id": "OL911M",
        "work": BOOK,
        "isbn13": "9781000000023",
        "pages": 298,
        "publisher": "Second Fixture House",
        "date": "2010",
        "language": "spa",
        "cover": None,
    },
    {
        "id": "OL920M",
        "work": "OL920W",
        "isbn13": "9781000000030",
        "pages": 212,
        "publisher": "Fixture Press",
        "date": "1994",
        "language": "eng",
        "cover": 9201,
    },
    {
        "id": "OL930M",
        "work": "OL930W",
        "isbn13": "9781000000047",
        "pages": 455,
        "publisher": "Fixture Press",
        "date": "2008",
        "language": "eng",
        "cover": 9301,
    },
)
SCREEN_LINKS = {BOOK: (("movie", FILM, "Q910001"), ("tv", BOOK_SERIES, "Q910301"))}


def install() -> None:
    """Swap the fakes' rows for the ones above. The fakes read their tables on every request, so the order
    against their own `install()` does not matter; the tables are changed in place where others hold them."""
    from renar_backend import (
        _test_tmdb,
        _test_tmdb_series,
        _test_upstreams,
        _test_wikidata,
    )

    larkhollow = _test_tmdb.SERIES[_test_tmdb_series.SHOW_ID]
    _test_tmdb.MOVIES.clear()
    _test_tmdb.MOVIES.update(FILMS)
    _test_tmdb.SERIES.clear()
    _test_tmdb.SERIES.update(SHOWS)
    _test_tmdb.SERIES[_test_tmdb_series.SHOW_ID] = larkhollow
    _test_upstreams.WORKS = WORKS
    _test_upstreams.EDITIONS = EDITIONS
    _test_wikidata.SCREEN_LINKS = SCREEN_LINKS
    _test_wikidata.BOOK_OF_ITEM = {item: work for work, screens in SCREEN_LINKS.items() for _, _, item in screens}
