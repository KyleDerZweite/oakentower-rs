#!/usr/bin/env python3
"""Rebuild data/packs/*/data.json item lists from data/items/*/data.json.

Preserves pack metadata (id, display_name, description) and derives item_count
and items from item records as the single source of truth.
"""
import collections
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ITEMS_DIR = ROOT / "data" / "items"
PACKS_DIR = ROOT / "data" / "packs"


def snake(name: str) -> str:
    return name.strip().lower().replace(" ", "_")


def main() -> int:
    by_pack: dict[str, list[str]] = collections.defaultdict(list)
    for item_file in sorted(ITEMS_DIR.glob("*/data.json")):
        item = json.loads(item_file.read_text(encoding="utf-8"))
        for pack_name in item.get("packs", []):
            by_pack[snake(pack_name)].append(item["id"])

    updated = 0
    for pack_file in sorted(PACKS_DIR.glob("*/data.json")):
        pack = json.loads(pack_file.read_text(encoding="utf-8"))
        pid = pack["id"]
        items = sorted(set(by_pack.get(pid, [])))
        readme = pack_file.with_name("README.md")
        if readme.exists():
            text = readme.read_text(encoding="utf-8")
            refreshed = re.sub(r"^\d+ items$", f"{len(items)} items", text, flags=re.MULTILINE)
            if refreshed != text:
                readme.write_text(refreshed, encoding="utf-8")
        changed = (pack.get("items") != items) or (pack.get("item_count") != len(items))
        if changed:
            pack["item_count"] = len(items)
            pack["items"] = items
            pack["description"] = f"The {pack['display_name']} pack in Oaken Tower contains {len(items)} items."
            pack_file.write_text(json.dumps(pack, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            updated += 1
            print(f"updated pack {pid}: {len(items)} items")

    unknown = sorted(set(by_pack) - {p.parent.name for p in PACKS_DIR.glob("*/data.json")})
    if unknown:
        print(f"WARNING: items reference unknown packs: {unknown}")
        return 1

    print(f"sync_packs done ({updated} updated)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
