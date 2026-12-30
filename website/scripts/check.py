"""Check local links, downloads and price arithmetic after building the site."""
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlsplit
from decimal import Decimal

class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.ids = set()
        self.links = []
        self.prices = []
        self.feed(path.read_text())

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            assert attrs["id"] not in self.ids, attrs["id"]
            self.ids.add(attrs["id"])
        if "data-aud" in attrs:
            self.prices.append(Decimal(attrs["data-aud"]))
        for attr in ("href", "src"):
            if attr in attrs:
                self.links.append(attrs[attr])
        if "srcset" in attrs:
            self.links.extend(item.split()[0] for item in attrs["srcset"].split(","))

root = Path("dist")
pages = {file.name: Page(file) for file in root.glob("*.html")}
installers = set()
for name, page in pages.items():
    downloads = [link for link in page.links if urlsplit(link).path.endswith((".zip", ".dmg"))]
    assert downloads and all(urlsplit(link).path.endswith("/interlupe.dmg") or link == "interlupe.dmg"
                             for link in downloads), (name, downloads)
    installers.update(downloads)
    for link in page.links:
        url = urlsplit(link)
        if url.scheme:
            continue
        target = "index.html" if url.path == "./" else url.path or name
        assert (root / target).is_file(), (name, link)
        if url.fragment:
            assert url.fragment in pages[target].ids, (name, link)

assert len(installers) == 1, installers
board, *totals = pages["index.html"].prices
assert totals == [board * count for count in (1, 2, 4)]
comparison = pages["video-sync-vs-lupa.html"].prices
assert comparison[1::2] == totals
assert comparison[::2] == [comparison[0] * count for count in (1, 2, 4)]
print(f"Checked {len(pages)} pages and board-only pricing")
