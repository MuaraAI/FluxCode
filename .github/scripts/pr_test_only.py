#!/usr/bin/env python3
"""Exit 0 when every relevant change between base and head is test-only.

The perf job builds both binaries with the release profile. A change that
only touches #[cfg(test)] code produces an identical binary on purpose, so
the stale-build guard there must not fire for it. "Relevant" is the same set
the guard already watches: src, build.rs, Cargo.toml, Cargo.lock and vendor
(minus the Windows-only crate that never reaches the Linux binary).

A file counts as test-only when stripping every #[cfg(test)] item from both
versions leaves identical text. Non-Rust files and Rust files outside src
never count, so a real code change still fails the guard.
"""

import argparse
import re
import sys
from pathlib import Path

EXCLUDED_PREFIX = Path("vendor/gpui-fast-windows")
ROOT_FILES = {"build.rs", "Cargo.toml", "Cargo.lock"}

CFG_TEST = re.compile(r"#\[\s*cfg\s*\(([^]]*)\)\s*\]")


def is_cfg_test(line):
    m = CFG_TEST.search(line)
    if not m:
        return False
    inner = re.sub(r"\s+", "", m.group(1))
    return inner.startswith("test,") or inner in ("test", "any(test)", "all(test)") or \
        inner.startswith(("any(test,", "all(test,"))


def strip_test_items(text):
    lines = text.splitlines()
    out = []
    i = 0
    while i < len(lines):
        if not is_cfg_test(lines[i]):
            out.append(lines[i])
            i += 1
            continue
        i += 1
        # Skip any further attribute lines attached to the same item.
        while i < len(lines) and lines[i].lstrip().startswith("#["):
            i += 1
        # Skip the item itself: up to its closing brace, or its semicolon.
        depth = 0
        seen_brace = False
        while i < len(lines):
            line = lines[i]
            code = strip_strings_and_comments(line)
            depth += code.count("{") - code.count("}")
            seen_brace = seen_brace or "{" in code
            i += 1
            if seen_brace and depth <= 0:
                break
            if not seen_brace and code.rstrip().endswith(";"):
                break
    return "\n".join(out)


def strip_strings_and_comments(line):
    out = []
    i = 0
    in_str = False
    esc = False
    while i < len(line):
        c = line[i]
        if in_str:
            if esc:
                esc = False
            elif c == "\\":
                esc = True
            elif c == '"':
                in_str = False
            i += 1
            continue
        if c == '"':
            in_str = True
            out.append('""')
            i += 1
        elif c == "/" and line[i:i + 2] == "//":
            break
        elif c == "r" and line[i:i + 2] in ('r"', 'r#'):
            # Raw string: jump to its closing quote.
            j = line.find('"', i)
            if j == -1:
                break
            hashes = line[i + 1:j].count("#")
            end = line.find('"' + "#" * hashes, j)
            out.append('""')
            i = len(line) if end == -1 else end + 1 + hashes
        else:
            out.append(c)
            i += 1
    return "".join(out)


def relevant_files(base, head):
    seen = set()
    for root in (base, head):
        for path in (root / "src").rglob("*"):
            if path.is_file():
                seen.add(path.relative_to(root))
        for name in ROOT_FILES:
            if (root / name).is_file():
                seen.add(Path(name))
        vendor = root / "vendor"
        if vendor.is_dir():
            for path in vendor.rglob("*"):
                if path.is_file():
                    rel = path.relative_to(root)
                    if rel.parts[:2] != EXCLUDED_PREFIX.parts:
                        seen.add(rel)
    return sorted(seen)


def is_test_only_relevant_change(rel, base_text, head_text):
    if rel.suffix != ".rs" or rel.parts[0] != "src":
        return False
    return strip_test_items(base_text) == strip_test_items(head_text)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base-dir", required=True)
    parser.add_argument("--head-dir", required=True)
    args = parser.parse_args()
    base = Path(args.base_dir)
    head = Path(args.head_dir)
    for rel in relevant_files(base, head):
        base_path = base / rel
        head_path = head / rel
        base_text = base_path.read_text(errors="replace") if base_path.is_file() else None
        head_text = head_path.read_text(errors="replace") if head_path.is_file() else None
        if base_text == head_text:
            continue
        if base_text is None or head_text is None or \
                not is_test_only_relevant_change(rel, base_text, head_text):
            print(f"not test-only: {rel}")
            return 1
        print(f"test-only change: {rel}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
