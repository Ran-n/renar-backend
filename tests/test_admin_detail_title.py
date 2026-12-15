#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:36:53.656322
Revised: 2026/12/14 04:36:53.656322


The admin user-detail page escapes its title once, inside the document builder
(routers/admin/users.py), so a title passed in raw can't reach the page as HTML."""

import pytest

from renar_backend.routers.admin import users

pytestmark = pytest.mark.regression


def test_the_title_is_escaped_inside_the_document():
    """Regression: the builder took a pre-escaped title, so a raw one put markup
    straight into the <title> element."""
    page = users._detail_document("<b>a</b> & c", "body")

    assert "<title>&lt;b&gt;a&lt;/b&gt; &amp; c &middot; renar</title>" in page
    assert "<b>a</b>" not in page
