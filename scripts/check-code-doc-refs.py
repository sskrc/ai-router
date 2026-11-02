#!/usr/bin/env python3
"""Check that the documents the code's comments name exist, and hold the ids
named with them.

Code points at documents by file name only (CLAUDE.md: documents move between
open/ and done/), e.g. `security-review-fixes-2026-10-06.md SR-54`. A name that no
file under docs/ has, or an id that the named document does not contain, is a
reference that leads nowhere.

usage: scripts/check-code-doc-refs.py      (exit 1 when something is wrong)
"""
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CODE_SUFFIXES = {".rs", ".ts", ".tsx", ".js", ".mjs", ".py", ".sh", ".dart", ".css", ".sql", ".toml", ".yml", ".yaml"}
# A document name in a comment: a dated note (`<slug>-YYYY-MM-DD.md`), or a
# path under docs/. Other `*.md` in code are file names the code handles.
DOC_NAME = re.compile(r"(?<![\w/.-])((?:docs/[\w./-]*/)?[a-z0-9][a-z0-9_.-]*-\d{4}-\d{2}-\d{2}(?:-remaining)?\.md|docs/[\w./-]+\.md)\b")
# `<name>.md <ID>` or `<name>.md の <ID>`, and ids listed after it (`SR-1, SR-2`).
REFERENCE = re.compile(r"([a-z0-9][a-z0-9_.-]*-\d{4}-\d{2}-\d{2}(?:-remaining)?\.md)((?:[\s:,、・とのやや段]+(?:[A-Z]{1,3}-\d+[a-z]?))+)")
ID = re.compile(r"[A-Z]{1,3}-\d+[a-z]?")


def tracked_code_files():
    listed = subprocess.run(["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, check=True).stdout
    for name in listed.splitlines():
        path = ROOT / name
        if name.startswith("docs/") or "/node_modules/" in name or "/public/libs/" in name:
            continue
        if path.suffix in CODE_SUFFIXES or name in ("async-setup.sh",):
            yield name, path


def doc_index():
    by_name = {}
    for path in (ROOT / "docs").rglob("*.md"):
        by_name.setdefault(path.name, []).append(path)
    for path in ROOT.glob("*.md"):
        by_name.setdefault(path.name, []).append(path)
    for path in (ROOT / "apps").glob("*/*.md"):
        by_name.setdefault(path.name, []).append(path)
    return by_name


def main():
    docs = doc_index()
    texts = {}
    missing, unknown_ids = [], []
    for name, path in tracked_code_files():
        try:
            text = path.read_text(encoding="utf-8")
        except (UnicodeDecodeError, FileNotFoundError):
            continue
        for number, line in enumerate(text.splitlines(), 1):
            for match in DOC_NAME.finditer(line):
                doc = match.group(1)
                if doc.startswith("docs/AI/"):
                    # The working notes move between open/ and done/: code
                    # names them by file name only (CLAUDE.md).
                    missing.append(f"{name}:{number}: {doc} (name it without the path)")
                elif not ((ROOT / doc).is_file() if doc.startswith("docs/") else doc in docs):
                    missing.append(f"{name}:{number}: {doc}")
            for match in REFERENCE.finditer(line):
                doc = match.group(1)
                if doc not in docs:
                    continue
                if doc not in texts:
                    texts[doc] = "\n".join(p.read_text(encoding="utf-8") for p in docs[doc])
                for ident in ID.findall(match.group(2)):
                    if not re.search(rf"(?<![\w-]){re.escape(ident)}(?![\d])", texts[doc]):
                        unknown_ids.append(f"{name}:{number}: {doc} has no {ident}")
    for heading, items in (("documents that do not exist", missing), ("ids the named document does not have", unknown_ids)):
        if items:
            print(f"{heading} ({len(items)}):")
            for item in items:
                print("  " + item)
    if missing or unknown_ids:
        return 1
    print("OK: every document the code names exists, with the ids named")
    return 0


if __name__ == "__main__":
    sys.exit(main())
