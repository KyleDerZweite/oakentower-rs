## Data correction

- Record ID and field
- Current value → corrected value
- Game version observed

## Evidence

<!-- How can a reviewer reproduce the observation? Include relevant packs or perks.
     For items, specify the star level and any modifiers.
     For presents, distinguish an offered reward from a selected reward.
     Keep raw extractions and private evidence out of the PR. -->

## Checks

- [ ] `python3 scripts/validate.py` passes and the diff contains only the intended change.
- [ ] Run `python3 scripts/sync_collections.py` and `python3 scripts/gallery.py` when catalog records change, or `python3 scripts/format_json.py` when `data/build-codes/` changes.
