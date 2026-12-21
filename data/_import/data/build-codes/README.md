# Build codes

Community-collected build codes grouped by day, one `<day>.json` file per day
(for example `01.json`). Each file is a JSON array of build-code strings.

Leave existing entries intact when adding new codes. Format with 2-space
indentation, LF line endings, and a trailing newline:

```sh
python3 scripts/format_json.py
```

To format staged build-code files automatically on commit:

```sh
git config core.hooksPath .githooks
```
