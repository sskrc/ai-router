#!/usr/bin/env python3
"""Check the relative links in README.md and docs/**/*.md.

A link fails when its target file does not exist, or when its #fragment
points into a Markdown file that has no heading with that anchor. Anchors
follow GitHub's rule: lower-case the heading, keep letters, numbers, marks,
spaces, `-` and `_`, then turn each space into `-` (an emoji such as `⏸` is
dropped, so `## [-] ⏸ 10. x` is `#---10-x`). A repeated heading gets `-1`,
`-2`, ... Fenced code blocks and inline code are not read, so example paths
written as code are not links.

The documents under docs/AI move between open/ and done/ (CLAUDE.md), which is
what breaks links; run this after moving one. Exit status 1 when any link is
broken.

A target counts only if git would commit it (tracked, or new and not ignored):
a link into an ignored directory such as native-stack/ resolves on a machine
that has it but not in a clean checkout, which is where CI runs this.
"""
import collections
import os
import re
import subprocess
import sys
import unicodedata

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
LINK = re.compile(r'!?\[[^\]]*\]\(([^)\s]+)\)')
SCHEME = re.compile(r'[a-z][a-z0-9+.-]*:', re.I)


def slug(heading):
    text = re.sub(r'<[^>]+>', '', heading)
    text = re.sub(r'\[([^\]]*)\]\([^)]*\)', r'\1', text)
    text = text.replace('`', '').strip().lower()
    kept = (ch for ch in text if ch in ' -_' or unicodedata.category(ch)[0] in 'LNM')
    return ''.join(kept).replace(' ', '-')


def prose_lines(path):
    """(line number, text) outside fenced code, with inline code removed."""
    in_fence = False
    with open(path, encoding='utf-8') as source:
        for number, line in enumerate(source, 1):
            if line.lstrip().startswith('```'):
                in_fence = not in_fence
                continue
            if not in_fence:
                yield number, re.sub(r'`[^`]*`', '', line)


_anchors = {}


def anchors(path):
    if path not in _anchors:
        seen = collections.Counter()
        found = set()
        for _, line in prose_lines(path):
            heading = re.match(r'^#{1,6}\s+(.*?)\s*#*\s*$', line)
            if heading:
                base = slug(heading.group(1))
                found.add(base if seen[base] == 0 else f'{base}-{seen[base]}')
                seen[base] += 1
            found.update(re.findall(r'<a\s+(?:name|id)="([^"]+)"', line))
        _anchors[path] = found
    return _anchors[path]


def committable_paths():
    """Every file git would commit, and every directory holding one."""
    listing = subprocess.run(
        ['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard'],
        cwd=ROOT, capture_output=True, check=True).stdout.decode()
    paths = {ROOT}
    for relative in filter(None, listing.split('\0')):
        while relative:
            paths.add(os.path.join(ROOT, relative))
            relative = os.path.dirname(relative)
    return paths


def imported_records():
    """The records copied from the first repository when this repository was split off
    (docs/AI/imported-from-origin.txt, one path per line). They link to
    documents that stayed there, so they are not read; a record written here is."""
    listing = os.path.join(ROOT, 'docs', 'AI', 'imported-from-origin.txt')
    if not os.path.exists(listing):
        return set()
    with open(listing, encoding='utf-8') as source:
        return {os.path.join(ROOT, line.strip()) for line in source if line.strip()}


def main():
    committable = committable_paths()
    imported = imported_records()
    files = [os.path.join(ROOT, 'README.md')]
    for directory, _, names in os.walk(os.path.join(ROOT, 'docs')):
        files += [os.path.join(directory, name) for name in names
                  if name.endswith('.md') and os.path.join(directory, name) not in imported]
    broken = []
    for path in sorted(files):
        for number, line in prose_lines(path):
            for match in LINK.finditer(line):
                target = match.group(1)
                if SCHEME.match(target):
                    continue
                file_part, _, fragment = target.partition('#')
                resolved = path if not file_part else os.path.normpath(
                    os.path.join(os.path.dirname(path), file_part))
                where = f'{os.path.relpath(path, ROOT)}:{number}'
                if not os.path.exists(resolved):
                    broken.append(f'{where}  no such file  {target}')
                elif resolved not in committable:
                    broken.append(f'{where}  ignored by git (missing in a clean checkout)  {target}')
                elif fragment and resolved.endswith('.md') and fragment not in anchors(resolved):
                    broken.append(f'{where}  no such heading  {target}')
    for line in broken:
        print(line)
    print(f'{len(files)} files, {len(broken)} broken links', file=sys.stderr)
    return 1 if broken else 0


if __name__ == '__main__':
    sys.exit(main())
