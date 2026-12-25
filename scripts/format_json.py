#!/usr/bin/env python3
"""Format build-code JSON files with 2-space indentation.

Never modifies data/locales/*.json (original shipped locale bytes).
"""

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


def format_file(path: Path) -> bool:
    if is_locale(path):
        print(f"skip locale: {path}", file=sys.stderr)
        return False
    raw = path.read_text(encoding="utf-8")
    data = json.loads(raw)
    formatted = json.dumps(data, indent=2, ensure_ascii=False) + "\n"
    if formatted == raw:
        return False
    path.write_text(formatted, encoding="utf-8", newline="\n")
    return True


def main(argv: list[str]) -> int:
    targets = [Path(p) for p in argv] if argv else sorted(BUILD_CODES_DIR.glob("*.json"))
    changed = 0
    for path in targets:
        if path.suffix != ".json" or not path.exists():
            continue
        if format_file(path):
            changed += 1
            print(f"formatted: {path}")
    return 0 if changed >= 0 else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
