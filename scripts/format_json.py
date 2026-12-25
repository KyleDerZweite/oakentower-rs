#!/usr/bin/env python3
"""Format build-code JSON files with 2-space indentation.

Never modifies data/locales/*.json (original shipped locale bytes).
"""

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOCALES_DIR = (ROOT / "data" / "locales").resolve()
BUILD_CODES_DIR = ROOT / "data" / "build-codes"


def is_locale(path: Path) -> bool:
    try:
        return path.resolve().is_relative_to(LOCALES_DIR)
    except ValueError:
        return False


def format_file(path: Path, check: bool = False) -> bool:
    if is_locale(path):
        print(f"skip locale: {path}", file=sys.stderr)
        return False
    raw = path.read_text(encoding="utf-8")
    data = json.loads(raw)
    formatted = json.dumps(data, indent=2, ensure_ascii=False) + "\n"
    if formatted == raw:
        return False
    if not check:
        path.write_text(formatted, encoding="utf-8", newline="\n")
    return True


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Format or check build-code JSON files.")
    parser.add_argument(
        "--check",
        action="store_true",
        help="Check formatting without modifying files; exit non-zero if any file needs formatting.",
    )
    parser.add_argument("paths", nargs="*", help="Optional JSON file paths to format or check.")
    args = parser.parse_args(argv)

    targets = [Path(p) for p in args.paths] if args.paths else sorted(BUILD_CODES_DIR.glob("*.json"))
    changed = 0
    for path in targets:
        if path.suffix != ".json" or not path.exists():
            continue
        if format_file(path, check=args.check):
            changed += 1
            if args.check:
                print(f"needs formatting: {path}", file=sys.stderr)
            else:
                print(f"formatted: {path}")

    if args.check and changed > 0:
        print(
            f"format_json check failed ({changed} file(s) need formatting); run python3 scripts/format_json.py",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
