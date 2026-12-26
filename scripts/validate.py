#!/usr/bin/env python3
"""Local validation gate for oakentower-rs catalog and docs.

Checks JSON validity, id == directory name, pack/item cross-references,
reward and fixture cross-references, top-level data/ allowlist, relative markdown links,
em-dash bans, and literal game version placement.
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
    "lucky-shops",
    "packs",
    "perks",
    "potions",
    "presents",
    "rarities",
    "shop-pools",
    "slots",
    "status-effects",
    "tags",
]
REQUIRED_DATA_DIRS = set(SUBDIR_COLLECTIONS) | {
    "build-codes",
    "fixtures",
    "locales",
    "schema",
}
ALLOWED_DATA_DIRS = REQUIRED_DATA_DIRS | {
    "patch-notes",
    "ui",
}
ALLOWED_DATA_FILES = {"LICENSE"}
VERSION_RE = re.compile(r"\bv0\.\d+\.\d+(?:\.\d+)?\b")
FIXTURE_VERSION_RE = re.compile(r"^v[0-9]+\.[0-9]+\.[0-9]+(?:\.[0-9]+)?$")
LINK_RE = re.compile(r"!?\[[^\]]*\]\(([^)#]+)(?:#[^)]*)?\)")


def check_items(items: dict, packs: dict, tags: dict, rarities: dict) -> list[str]:
    errors = []
    keys = set(items)
    streamer_renames_seen: dict[str, str] = {}
    expected_packs = {pid: [] for pid in packs}
    expected_tags = {tid: [] for tid in tags}
    expected_rarities = {rid: [] for rid in rarities}
    stars = set("0123")
    for iid, item in sorted(items.items()):
        if not re.fullmatch(r"[a-z0-9]+(?:_[a-z0-9]+)*", iid):
            errors.append(f"{iid}: invalid item ID")
        for field in ("display_name", "locale_key", "rarity", "availability", "damage_type"):
            if field == "damage_type" and field not in item:
                continue
            if not isinstance(item.get(field), str) or not item[field].strip():
                errors.append(f"{iid}: invalid {field}")
        rarity = item.get("rarity")
        if isinstance(rarity, str) and rarity.strip():
            rid = rarity.strip().lower().replace(" ", "_")
            if rid not in rarities:
                errors.append(f"{iid}: unknown rarity {rarity!r}")
            else:
                expected_rarities[rid].append(iid)
        if type(item.get("intrinsic_lifesteal", False)) is not bool:
            errors.append(f"{iid}: invalid intrinsic_lifesteal")
        if "streamer_renames" in item:
            renames = item["streamer_renames"]
            if (not isinstance(renames, list) or not renames
                    or any(not isinstance(v, str) or not v.strip() for v in renames)
                    or len(renames) != len(set(renames))):
                errors.append(f"{iid}: invalid or duplicate streamer_renames")
            else:
                for name in renames:
                    if name in streamer_renames_seen:
                        errors.append(
                            f"{iid}: duplicate streamer_rename {name!r} (already used by {streamer_renames_seen[name]})"
                        )
                    else:
                        streamer_renames_seen[name] = iid
        for field in ("aliases", "tags", "packs"):
            values = item.get(field, [])
            if (not isinstance(values, list) or (field != "aliases" and not values)
                    or any(not isinstance(v, str) or not v.strip() for v in values)
                    or len(values) != len(set(values))):
                errors.append(f"{iid}: invalid or duplicate {field}")
                continue
            if field == "aliases":
                if item.get("locale_key") != iid and item.get("locale_key") not in values:
                    errors.append(f"{iid}: missing locale key alias")
                for key in values:
                    if not re.fullmatch(r"[a-z0-9_']+", key) or key in keys:
                        errors.append(f"{iid}: invalid or conflicting alias {key!r}")
                    keys.add(key)
            if field == "packs":
                for name in values:
                    pid = name.lower().replace(" ", "_")
                    if pid not in packs:
                        errors.append(f"{iid}: unknown pack {name!r}")
                    else:
                        expected_packs[pid].append(iid)
            if field == "tags":
                for name in values:
                    tid = name.lower().replace(" ", "_")
                    if tid not in tags:
                        errors.append(f"{iid}: unknown tag {name!r}")
                    else:
                        expected_tags[tid].append(iid)
        stats = item.get("star_stats")
        if (not isinstance(stats, dict) or set(stats) != stars
                or any(not isinstance(row, dict) or "cost" not in row
                       or any(type(v) not in (int, float) for v in row.values())
                       for row in stats.values())):
            errors.append(f"{iid}: invalid star_stats")
        abilities = item.get("abilities")
        if (not isinstance(abilities, dict) or not set(abilities) <= stars
                or any(not isinstance(v, str) for v in abilities.values())):
            errors.append(f"{iid}: invalid abilities")
    for label, col, expected in (
        ("pack", packs, expected_packs),
        ("tag", tags, expected_tags),
        ("rarity", rarities, expected_rarities),
    ):
        for cid, ids in expected.items():
            entry = col[cid]
            if entry.get("items") != ids or entry.get("item_count") != len(ids):
                errors.append(f"{cid}: {label} membership or count differs from items, run sync_collections.py")
    return errors


def check_shops(lucky: dict, pools: dict, items: dict) -> list[str]:
    errors = []

    def check_products(where: str, products) -> None:
        if not isinstance(products, list) or not products:
            errors.append(f"{where}: missing products")
            return
        for ref in products:
            col, _, slug = ref.partition("/") if isinstance(ref, str) else ("", "", "")
            if (col not in ("items", "potions", "candy", "presents")
                    or not slug or not (DATA / col / slug / "data.json").is_file()):
                errors.append(f"{where}: unknown product {ref!r}")

    orders = []
    in_pools = set()
    for pid, pool in sorted(pools.items()):
        where = f"shop-pools/{pid}"
        kind = pool.get("kind")
        if kind == "potions":
            check_products(where, pool.get("products"))
            continue
        if kind not in ("neutral", "neutral_duos", "pack"):
            errors.append(f"{where}: unknown kind {kind!r}")
            continue
        if kind == "pack":
            orders.append(pool.get("order"))
            check_products(where, [pool.get("essence")])
        by_rarity = pool.get("items")
        if not isinstance(by_rarity, dict) or list(by_rarity) != ["Common", "Rare", "Epic", "Legendary"]:
            errors.append(f"{where}: invalid items")
            continue
        for rarity, slugs in by_rarity.items():
            for slug in slugs:
                item = items.get(slug)
                if kind != "neutral_duos":
                    in_pools.add(slug)
                if item is None:
                    errors.append(f"{where}: unknown item {slug!r}")
                    continue
                if item.get("rarity") != rarity:
                    errors.append(f"{where}: {slug} is not {rarity}")
                if kind == "pack" and pool.get("display_name") not in item.get("packs", []):
                    errors.append(f"{where}: {slug} does not belong to the pack")
    if sorted(orders, key=str) != sorted(range(1, len(orders) + 1), key=str):
        errors.append("shop-pools: pack orders must count up from 1")
    for slug, item in sorted(items.items()):
        if (item.get("availability") == "shop_pool") != (slug in in_pools):
            errors.append(f"{slug}: availability differs from shop-pools")

    sources = {"regular", "owned_items", "legendary_items", "one_item",
               "random_potions", "pack_essences", "listed", "builds"}
    if set(lucky) != {f"roll{n}" for n in [*range(1, 36), 100]}:
        errors.append("lucky-shops: expected roll1 to roll35 and roll100")
    for lid, shop in sorted(lucky.items()):
        where = f"lucky-shops/{lid}"
        if lid != f"roll{shop.get('number')}" or shop.get("locale_key") != lid:
            errors.append(f"{where}: number or locale_key differs from ID")
        selection = shop.get("selection")
        if (not isinstance(selection, dict)
                or selection.get("chance_percent") not in (25, 35, 40, None)
                or type(selection.get("before_day_8")) is not bool):
            errors.append(f"{where}: invalid selection")
        if shop.get("offers") not in ("all", "first"):
            errors.append(f"{where}: invalid offers")
        if type(shop.get("seen_in_recorded_shop")) is not bool:
            errors.append(f"{where}: invalid seen_in_recorded_shop")
        source = shop.get("source")
        if source not in sources:
            errors.append(f"{where}: unknown source {source!r}")
        elif source == "listed":
            if shop.get("draw") not in ("shuffled", "choose", "single"):
                errors.append(f"{where}: invalid draw")
            check_products(where, shop.get("products"))
        elif source == "builds":
            for build in shop.get("builds") or [{}]:
                entries = build.get("entries") or []
                if len(entries) != 7:
                    errors.append(f"{where}: a build needs seven entries")
                for entry in [*entries, build.get("eighth_entry")]:
                    check_products(where, entry if isinstance(entry, list) else [entry])
    return errors


def check_rewards(records: dict[str, dict]) -> list[str]:
    """Every reward of a present or chest must point to an existing record."""
    errors = []
    collections = {"item": "items", "potion": "potions", "candy": "candy"}

    def check(owner: str, kind: object, rid: object) -> None:
        if kind not in collections:
            errors.append(f"{owner}: unknown reward kind {kind!r}")
        elif rid not in records[collections[kind]]:
            errors.append(f"{owner}: unknown {kind} {rid!r}")

    for pid, present in sorted(records["presents"].items()):
        owner = f"presents/{pid}"
        if "rarity_by_roll" in present:
            for name in present["rarity_by_roll"]:
                if name.lower() not in records["rarities"]:
                    errors.append(f"{owner}: unknown rarity {name!r}")
            continue
        additions = present.get("conditional_additions", [])
        for reward in present.get("base_pool", []) + [a["reward"] for a in additions]:
            check(owner, reward.get("kind"), reward.get("id"))
            if "upgraded_id" in reward:
                check(owner, reward.get("kind"), reward["upgraded_id"])
        for addition in additions:
            below, roll_max = addition.get("below"), addition.get("roll_max")
            if type(below) is not int or type(roll_max) is not int or not 0 < below <= roll_max:
                errors.append(f"{owner}: invalid roll for {addition['reward'].get('id')!r}")

    for cid, chest in sorted(records["chest"].items()):
        owner = f"chest/{cid}"
        for candidate in chest.get("candidates", []):
            if isinstance(candidate, dict):
                check(owner, "potion", candidate.get("id"))
                if candidate.get("pack") not in records["packs"]:
                    errors.append(f"{owner}: unknown pack {candidate.get('pack')!r}")
            else:
                check(owner, "item", candidate)
                # Merge chests list the items of their rarity.
                rarity = records["items"].get(candidate, {}).get("rarity")
                if "rarity" in chest and rarity != chest["rarity"]:
                    errors.append(f"{owner}: {candidate} is {rarity}, not {chest['rarity']}")
        if "linked_item" in chest:
            check(owner, "item", chest["linked_item"])
    return errors


def check_fixtures(items: dict, slots: dict, perks: dict, game_version: str) -> list[str]:
    errors = []
    valid_slot_kinds = set(slots) | {"normal"}

    schema_file = DATA / "schema" / "fixture.schema.json"
    if not schema_file.is_file():
        errors.append("missing required schema: data/schema/fixture.schema.json")
    else:
        try:
            text = schema_file.read_text(encoding="utf-8")
            obj = json.loads(text)
            if not isinstance(obj, dict):
                errors.append("expected object in data/schema/fixture.schema.json")
            if "—" in text:
                errors.append("em-dash in data/schema/fixture.schema.json")
        except Exception as exc:
            errors.append(f"invalid JSON data/schema/fixture.schema.json: {exc}")

    fixtures_dir = DATA / "fixtures"
    if not fixtures_dir.is_dir():
        errors.append("missing required directory: data/fixtures")
        return errors

    encounters = {"combat": "pvp", "oak": "the_oak"}
    for folder in encounters:
        if not (fixtures_dir / folder).is_dir():
            errors.append(f"missing required directory: data/fixtures/{folder}")

    for jf in sorted(fixtures_dir.rglob("*.json")):
        rel = jf.relative_to(ROOT)
        try:
            text = jf.read_text(encoding="utf-8")
            obj = json.loads(text)
        except Exception as exc:
            errors.append(f"invalid JSON {rel}: {exc}")
            continue
        if not isinstance(obj, dict):
            errors.append(f"expected object in {rel}")
            continue
        if "—" in text:
            errors.append(f"em-dash in {rel}")
        meta = obj.get("meta")
        if not isinstance(meta, dict):
            errors.append(f"{rel}: missing or invalid meta object")
        else:
            expected = encounters.get(str(jf.parent.relative_to(fixtures_dir)))
            encounter = meta.get("encounter")
            if expected is None or ("pvp" if encounter is None else encounter) != expected:
                errors.append(f"{rel}: encounter does not match fixture directory")
            fixture_version = meta.get("game_version")
            if not isinstance(fixture_version, str) or not FIXTURE_VERSION_RE.fullmatch(fixture_version):
                errors.append(
                    f"{rel}: meta.game_version {fixture_version!r} must use canonical vX.Y.Z.W or vX.Y.Z format"
                )
            elif game_version and fixture_version != game_version:
                errors.append(
                    f"{rel}: meta.game_version {fixture_version!r} does not match GAME_VERSION {game_version!r}"
                )
        for side_name in ("player", "opponent"):
            side = obj.get(side_name)
            if not isinstance(side, dict):
                errors.append(f"{rel}: missing or invalid {side_name} object")
                continue
            for perk_id in side.get("perks") or []:
                if not isinstance(perk_id, str) or perk_id not in perks:
                    errors.append(f"{rel}: {side_name} references unknown perk {perk_id!r}")
            side_slots = side.get("slots")
            if not isinstance(side_slots, list):
                errors.append(f"{rel}: {side_name}.slots must be a list")
                continue
            seen_indices: set[int] = set()
            for idx, slot in enumerate(side_slots):
                if not isinstance(slot, dict):
                    errors.append(f"{rel}: {side_name}.slots[{idx}] must be an object")
                    continue
                slot_index = slot.get("slot_index")
                if isinstance(slot_index, int) and not isinstance(slot_index, bool):
                    if slot_index in seen_indices:
                        errors.append(f"{rel}: {side_name} has duplicate slot_index {slot_index}")
                    seen_indices.add(slot_index)
                slot_kind = slot.get("slot_kind")
                if slot_kind is not None:
                    if not isinstance(slot_kind, str) or slot_kind not in valid_slot_kinds:
                        errors.append(
                            f"{rel}: {side_name}.slots[{idx}] has unknown slot_kind {slot_kind!r}"
                        )
                item = slot.get("item")
                if isinstance(item, dict):
                    slug = item.get("slug")
                    if not isinstance(slug, str) or slug not in items:
                        errors.append(
                            f"{rel}: {side_name}.slots[{idx}] references unknown item {slug!r}"
                        )
    return errors


def main() -> int:
    errors: list[str] = []

    if not DATA.is_dir():
        print("ERROR: missing data/ directory", file=sys.stderr)
        return 1

    # 0. Top-level data/ allowlist and required directories
    for entry in sorted(DATA.iterdir()):
        if entry.is_dir():
            if entry.name not in ALLOWED_DATA_DIRS:
                errors.append(f"unexpected directory under data/: {entry.relative_to(ROOT)}")
        else:
            if entry.name not in ALLOWED_DATA_FILES:
                errors.append(f"unexpected file under data/: {entry.relative_to(ROOT)}")

    for req_dir in sorted(REQUIRED_DATA_DIRS):
        if not (DATA / req_dir).is_dir():
            errors.append(f"missing required directory: data/{req_dir}")

    # 1. Subdir collections: valid JSON and id == dir.name
    items = {}
    packs = {}
    tags = {}
    rarities = {}
    slots = {}
    perks = {}
    records: dict[str, dict] = {col: {} for col in SUBDIR_COLLECTIONS}
    for col in SUBDIR_COLLECTIONS:
        col_dir = DATA / col
        if not col_dir.is_dir():
            continue
        entry_dirs = sorted(p for p in col_dir.iterdir() if p.is_dir())
        if not entry_dirs:
            errors.append(f"empty collection directory: data/{col}")
            continue
        for entry_dir in entry_dirs:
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
            if not isinstance(obj, dict):
                errors.append(f"expected object in {data_file.relative_to(ROOT)}")
                continue
            if obj.get("id") != entry_dir.name:
                errors.append(f"id mismatch in {data_file.relative_to(ROOT)}: {obj.get('id')!r} != {entry_dir.name!r}")
            if "—" in text:
                errors.append(f"em-dash in {data_file.relative_to(ROOT)}")
            records[col][entry_dir.name] = obj
            if col == "items":
                items[entry_dir.name] = obj
            elif col == "packs":
                packs[entry_dir.name] = obj
            elif col == "tags":
                tags[entry_dir.name] = obj
            elif col == "rarities":
                rarities[entry_dir.name] = obj
            elif col == "slots":
                slots[entry_dir.name] = obj
            elif col == "perks":
                perks[entry_dir.name] = obj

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

    # 4. Cross-checks for items and fixtures
    game_version_file = ROOT / "GAME_VERSION"
    if not game_version_file.is_file():
        errors.append("missing required file: GAME_VERSION")
        game_version = ""
    else:
        game_version = game_version_file.read_text(encoding="utf-8").strip()
        if not FIXTURE_VERSION_RE.fullmatch(game_version):
            errors.append(f"GAME_VERSION {game_version!r} must use canonical vX.Y.Z.W or vX.Y.Z format")

    errors.extend(check_items(items, packs, tags, rarities))
    errors.extend(check_shops(records["lucky-shops"], records["shop-pools"], items))
    errors.extend(check_rewards(records))
    errors.extend(check_fixtures(items, slots, perks, game_version))

    # 5. Markdown links, em-dashes, and version literals
    md_files = (
        list(ROOT.glob("*.md"))
        + list((ROOT / "docs").glob("**/*.md"))
        + list((ROOT / ".github").glob("**/*.md"))
        + list((ROOT / ".agents").glob("**/*.md"))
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

    print(f"validate passed ({len(items)} items checked, 0 errors)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
