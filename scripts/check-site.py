#!/usr/bin/env python3
"""Check generated HTML, local links, tab wiring and self-hosted assets."""
from html.parser import HTMLParser
from pathlib import Path
import re
import sys
from urllib.parse import unquote, urlsplit


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.ids, self.links, self.controls, self.canonical = set(), [], [], ''
        self.h1 = 0
        self.feed(path.read_text())

    def handle_starttag(self, tag, attributes):
        attrs = dict(attributes)
        if attrs.get('id'):
            assert attrs['id'] not in self.ids, f'Duplicate id: {attrs["id"]}'
            self.ids.add(attrs['id'])
        if tag == 'h1':
            self.h1 += 1
        if tag == 'img':
            assert 'alt' in attrs, 'Image missing alternative text'
        if tag == 'link' and attrs.get('rel') == 'canonical':
            self.canonical = attrs['href']
        for name in ('src', 'href'):
            if name in attrs:
                self.links.append(attrs[name])
        if attrs.get('srcset'):
            self.links.extend(item.strip().split()[0] for item in attrs['srcset'].split(','))
        for name in ('aria-controls', 'aria-labelledby', 'data-copy-target'):
            self.controls.extend(attrs.get(name, '').split())


def check(root):
    pages = {p.name: Page(p) for p in root.glob('*.html')}
    assert 'index.html' in pages and '404.html' in pages, 'Missing entry or error page'
    base = urlsplit(pages['index.html'].canonical).path or '/'
    for name, page in pages.items():
        assert page.h1 == 1, f'{name}: expected one primary heading'
        assert all(control in page.ids for control in page.controls), f'{name}: broken control reference'
        text = (root / name).read_text()
        assert '{{' not in text and 'ph-link' not in text and 'placeholder' not in text.lower(), f'{name}: unfinished template'
        for link in page.links:
            assert link != '#', f'{name}: empty destination'
            parsed = urlsplit(link)
            if parsed.scheme or parsed.netloc:
                assert parsed.scheme in ('https', 'mailto'), f'{name}: unsupported external URL'
                continue
            path = unquote(parsed.path)
            if path.startswith('/'):
                assert path.startswith(base), f'{name}: asset outside Pages base path: {path}'
                path = path[len(base):]
            target = root / (path or name)
            if target.is_dir():
                target /= 'index.html'
            assert target.resolve().is_relative_to(root.resolve()), f'{name}: path escapes website'
            assert target.is_file(), f'{name}: missing {link}'
            if parsed.fragment:
                assert parsed.fragment in pages[target.name].ids, f'{name}: missing anchor {link}'
    for css in root.glob('*.css'):
        for url in re.findall(r'url\(["\']?([^\)"\']+)', css.read_text()):
            assert (css.parent / url).is_file(), f'Missing CSS asset {url}'
    print(f'PASS: {len(pages)} pages, local links, anchors, controls and all referenced assets')


if __name__ == '__main__':
    check(Path(sys.argv[1] if len(sys.argv) > 1 else 'dist/site'))
