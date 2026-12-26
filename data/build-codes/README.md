# Build codes

Build codes grouped by the day of the run, one `<day>.json` file per day (for
example `01.json`). Each file is a JSON array of build-code strings.

| Files | Copied from the game | Generated from recorded boards |
| --- | --- | --- |
| `01.json` to `09.json` | The first entry | All others |
| `10.json` to `16.json` | All | None |

28 codes were copied from the game. The first codes of days 5 and 6, 7 and 8,
and 9 and 10 are equal, so 25 of them differ.

The other 143 were generated from the opponents of recorded fights. They have a
rating of 0 and a name that starts with `opp-`. Their `rank`, `luck`,
`towerskin`, `title`, `trophies`, `lives`, `miriel`, `avatar` and `rating` are
placeholders, `encounters` holds only the perk, and Types that an item gained can
be missing. Do not use them as evidence for how the game writes codes.

See [Build codes](../../docs/internals/13_build_codes.md) for the format and
[the name table](../build-code-names/) for the names inside.

Leave existing entries intact when adding new codes. Format with 2-space
indentation, LF line endings, and a trailing newline:

```sh
python3 scripts/format_json.py
```
