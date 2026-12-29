# Build codes

Build codes grouped by the day of the run, one `<day>.json` file per day (for
example `01.json`). Each file is a JSON array of build-code strings.

In `01.json` to `09.json`, the first entry was copied from the game. In
`10.json` to `16.json`, the entries that existed before the bulk import were
copied too. Later entries mix codes copied at the end of a run with generated
codes, and `18.json` to `22.json` hold only generated codes. A code copied from
the game carries the player's name.

364 codes were copied from the game. The first codes of days 5 and 6, 7 and 8,
and 9 and 10 are equal, so 361 of them differ.

The other 4,013 were generated from the opponents of recorded fights. They have a
rating of 0 and are named `Build` or have a name that starts with `opp-`. Their
`rank`, `luck`, `towerskin`, `title`, `trophies`, `lives`, `miriel`, `avatar` and
`rating` are placeholders, `encounters` holds at most the perk, and Types that an
item gained can be missing. Do not use them as evidence for how the game writes
codes.

See [Build codes](../../docs/internals/13_build_codes.md) for the format and
[the name table](../build-code-names/) for the names inside.

Leave existing entries intact when adding new codes. Format with 2-space
indentation, LF line endings, and a trailing newline:

```sh
python3 scripts/format_json.py
```
