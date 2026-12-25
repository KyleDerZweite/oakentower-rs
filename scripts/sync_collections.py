#!/usr/bin/env python3
"""Rebuild derived collection item lists from data/items/*/data.json.

Derives item_count and sorted items for:
- data/packs/*/data.json
- data/tags/*/data.json
- data/rarities/*/data.json

Preserves existing collection metadata (id, display_name, order, etc.) and
updates individual README item count lines when present.
"""
import collections
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ITEMS_DIR = ROOT / "data" / "items"
PACKS_DIR = ROOT / "data" / "packs"
TAGS_DIR = ROOT / "data" / "tags"
RARITIES_DIR = ROOT / "data" / "rarities"


def snake(name: str) -> str:
    return name.strip().lower().replace(" ", "_")


def update_readme_count(readme: Path, count: int) -> None:
    if not readme.exists():
        return
    text = readme.read_text(encoding="utf-8")
    refreshed = re.sub(r"^\d+ items$", f"{count} items", text, flags=re.MULTILINE)
    if refreshed != text:
        readme.write_text(refreshed, encoding="utf-8")


def sync_collection(
    label: str,
    col_dir: Path,
    by_id: dict[str, list[str]],
    update_description: bool = False,
) -> tuple[int, list[str]]:
    updated = 0
    for data_file in sorted(col_dir.glob("*/data.json")):
        entry = json.loads(data_file.read_text(encoding="utf-8"))
        cid = entry["id"]
        items = sorted(set(by_id.get(cid, [])))
        update_readme_count(data_file.with_name("README.md"), len(items))
        changed = (entry.get("items") != items) or (entry.get("item_count") != len(items))
        if changed:
            entry["item_count"] = len(items)
            entry["items"] = items
            if update_description:
                entry["description"] = (
                    f"The {entry['display_name']} pack in Oaken Tower contains {len(items)} items."
                )
            data_file.write_text(
                json.dumps(entry, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
            )
            updated += 1
            print(f"updated {label} {cid}: {len(items)} items")

    known = {p.parent.name for p in col_dir.glob("*/data.json")}
    unknown = sorted(set(by_id) - known)
    return updated, unknown


def main() -> int:
    by_pack: dict[str, list[str]] = collections.defaultdict(list)
    by_tag: dict[str, list[str]] = collections.defaultdict(list)
    by_rarity: dict[str, list[str]] = collections.defaultdict(list)

    for item_file in sorted(ITEMS_DIR.glob("*/data.json")):
        item = json.loads(item_file.read_text(encoding="utf-8"))
        iid = item["id"]
        for pack_name in item.get("packs", []):
            by_pack[snake(pack_name)].append(iid)
        for tag_name in item.get("tags", []):
            by_tag[snake(tag_name)].append(iid)
        rarity = item.get("rarity")
        if isinstance(rarity, str) and rarity.strip():
            by_rarity[snake(rarity)].append(iid)

    has_error = False
    for label, plural, col_dir, by_id, update_desc in (
        ("pack", "packs", PACKS_DIR, by_pack, True),
        ("tag", "tags", TAGS_DIR, by_tag, False),
        ("rarity", "rarities", RARITIES_DIR, by_rarity, False),
    ):
        updated, unknown = sync_collection(label, col_dir, by_id, update_description=update_desc)
        if unknown:
            print(f"WARNING: items reference unknown {plural}: {unknown}")
            has_error = True
        print(f"sync {plural} done ({updated} updated)")

    return 1 if has_error else 0


if __name__ == "__main__":
    raise SystemExit(main())
