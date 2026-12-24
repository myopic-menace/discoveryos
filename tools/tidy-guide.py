#!/usr/bin/env python3
"""Puts the owner's guide in the order a person reads it.

The guide's Markdown opens with what every build changed, which is thousands
of lines before the first thing to learn. This moves those parts to the end,
under a heading of their own, and leaves a short opening. Running it again
changes nothing.

    python3 tools/tidy-guide.py data/guide.html
    python3 tools/tidy-guide.py --check data/guide.html   (says what is wrong)
"""
import re
import sys

LAST = '<h1 id="what-each-build-changed">What each build changed</h1>'


# Links to parts whose names have changed since.
MOVED = {
    "#132-adding-the-4-tb-drives-library-to-steam": "#132-adding-the-second-drives-library-to-steam",
    "#9-file-history": "#9-getting-files-back",
}


def dead_links(page):
    ids = set(re.findall(r'id="([^"]+)"', page))
    return sorted(set(re.findall(r'href="#([^"]+)"', page)) - ids)


def tidy(page):
    for old, new in MOVED.items():
        page = page.replace(f'href="{old}"', f'href="{new}"')
    if LAST in page:
        return page
    # The opening: the guide's title, then everything up to the first line across.
    title = re.search(r"<h1 id=\"discoveryos--the-owners-guide\">.*?</h1>\n", page, re.S)
    start = page.index("<h2 id=\"start-here\">")
    opening = page[title.end():start]
    version = re.search(r"Version\s+([0-9.]+[0-9])", opening)
    short = (
        "<p><em>For anyone running DiscoveryOS, including people who have never used Linux before.</em></p>\n"
        f"<p><em>Last gone through for build {version.group(1)}. What every newer build changed is in "
        "Ground Control, under <strong>What's changed</strong>; what the older ones changed is "
        "<a href=\"#what-each-build-changed\">at the end of this guide</a>.</em></p>\n<hr />\n"
    )
    page = page[:title.end()] + short + page[start:]
    # Every build's changes, from the first of them to the first part of the guide.
    first = page.index("<h2 id=\"whats-new-in-build-")
    part = page.index("<h1 id=\"part-1--getting-started\">")
    news = page[first:part].rstrip()
    news = news.removesuffix("<hr />").rstrip()
    page = page[:first] + page[part:]
    end = page.rindex("</body>")
    page = page[:end] + "<hr />\n" + LAST + "\n" + news + "\n" + page[end:]
    # And the list of contents says where they went.
    glossary = re.search(r"<a href=\"#25-glossary\">Glossary</a></p>", page)
    if glossary:
        page = page[:glossary.end()] + "\n<p><a href=\"#what-each-build-changed\">What each build changed</a></p>" + page[glossary.end():]
    return page


if __name__ == "__main__":
    check = sys.argv[1] == "--check"
    path = sys.argv[-1]
    with open(path, encoding="utf-8") as f:
        before = f.read()
    after = tidy(before)
    if check:
        wrong = [f"a link goes nowhere: #{d}" for d in dead_links(before)]
        if after != before:
            wrong.append("the guide needs tools/tidy-guide.py")
        print("\n".join(wrong) or "the owner's guide is in order")
        sys.exit(1 if wrong else 0)
    if after != before:
        with open(path, "w", encoding="utf-8") as f:
            f.write(after)
