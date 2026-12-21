#!/usr/bin/env python3
"""Local validation gate for oakentower-data (no CI required).

Checks JSON validity, id == directory name, pack/item cross-references,
relative markdown links, em-dash bans, and literal game version placement.
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "data"
SUBDIR_COLLECTIONS = [
    "candy",
    "chest",
    "encounters",
    "items",
    "packs",
    "perks",
    "potions",
    "presents",
    "rarities",
    "slots",
    "status-effects",
    "tags",
]
VERSION_RE = re.compile(r"\bv0\.\d+\.\d+(?:\.\d+)?\b")
LINK_RE = re.compile(r"!?\[[^\]]*\]\(([^)#]+)(?:#[^)]*)?\)")


def main() -> int:
    errors: list[str] = []

    # 1. Subdir collections: valid JSON and id == dir.name
    item_ids: set[str] = set()
    for col in SUBDIR_COLLECTIONS:
        col_dir = DATA / col
        if not col_dir.is_dir():
            continue
        for entry_dir in sorted(p for p in col_dir.iterdir() if p.is_dir()):
            data_file = entry_dir / "data.json"
            if not data_file.is_file():
                errors.append(f"missing data.json: {entry_dir.relative_to(ROOT)}")
                continue
            try:
                text = data_file.read_text(encoding="utf-8")
                obj = json.loads(text)
            except Exception as exc:
                errors.append(f"invalid JSON {data_file.relative_to(ROOT)}: {exc}")
                continue
            if obj.get("id") != entry_dir.name:
                errors.append(f"id mismatch in {data_file.relative_to(ROOT)}: {obj.get('id')!r} != {entry_dir.name!r}")
            if "—" in text:
                errors.append(f"em-dash in {data_file.relative_to(ROOT)}")
            if col == "items":
                item_ids.add(entry_dir.name)

    # 2. Build codes: valid UTF-8 JSON
    bc_dir = DATA / "build-codes"
    if bc_dir.is_dir():
        for jf in sorted(bc_dir.glob("*.json")):
            try:
                json.loads(jf.read_text(encoding="utf-8"))
            except Exception as exc:
                errors.append(f"invalid JSON {jf.relative_to(ROOT)}: {exc}")

    # 3. Locales: valid JSON with utf-8-sig (BOM preserved)
    loc_dir = DATA / "locales"
    if loc_dir.is_dir():
        for jf in sorted(loc_dir.glob("*.json")):
            try:
                json.loads(jf.read_text(encoding="utf-8-sig"))
            except Exception as exc:
                errors.append(f"invalid locale JSON {jf.relative_to(ROOT)}: {exc}")

    # 4. Pack/item cross-references
    packs_dir = DATA / "packs"
    if packs_dir.is_dir() and item_ids:
        packed: set[str] = set()
        for pf in sorted(packs_dir.glob("*/data.json")):
            pack = json.loads(pf.read_text(encoding="utf-8"))
            for iid in pack.get("items", []):
                if iid not in item_ids:
                    errors.append(f"pack {pack['id']} references unknown item {iid}")
                packed.add(iid)
        orphans = sorted(item_ids - packed)
        if orphans:
            errors.append(f"items missing from all packs ({len(orphans)}): {', '.join(orphans[:10])}")

    # 5. Markdown links, em-dashes, and version literals
    md_files = (
        list(ROOT.glob("*.md"))
        + list((ROOT / "docs").glob("**/*.md"))
        + list((ROOT / ".github").glob("**/*.md"))
        + list((ROOT / ".agent").glob("**/*.md"))
        + list(DATA.glob("*/README.md"))
    )
    for mf in sorted(set(md_files)):
        rel = mf.relative_to(ROOT)
        text = mf.read_text(encoding="utf-8")
        if rel.name != "AGENTS.md" and "—" in text:
            errors.append(f"em-dash in {rel}")
        if rel.as_posix() not in {"PATCH-NOTES.md"} and not rel.as_posix().startswith("data/patch-notes/"):
            hits = VERSION_RE.findall(text)
            if hits:
                errors.append(f"literal version {hits[0]} in {rel}")
        for m in LINK_RE.finditer(text):
            target = m.group(1)
            if target.startswith(("http://", "https://", "mailto:")):
                continue
            resolved = (mf.parent / target).resolve()
            if not resolved.exists():
                errors.append(f"broken link in {rel}: {target}")

    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        print(f"validate failed with {len(errors)} error(s)", file=sys.stderr)
        return 1

    print(f"validate passed ({len(item_ids)} items checked, 0 errors)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
