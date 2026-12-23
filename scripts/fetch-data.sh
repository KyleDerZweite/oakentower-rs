#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
LOCK_FILE="${REPO_ROOT}/data.lock"
DEST_DIR="${REPO_ROOT}/data/.local"
REV_FILE="${DEST_DIR}/.rev"

OFFLINE=0
for arg in "$@"; do
  case "${arg}" in
    --offline)
      OFFLINE=1
      ;;
    *)
      echo "usage: $0 [--offline]" >&2
      exit 1
      ;;
  esac
done

if [[ "${OFFLINE}" -eq 1 ]]; then
  if [[ -d "${DEST_DIR}" ]]; then
    echo "data/.local exists (offline mode)"
    exit 0
  fi
  echo "error: data/.local does not exist and --offline was specified" >&2
  exit 1
fi

if [[ ! -f "${LOCK_FILE}" ]]; then
  echo "error: missing ${LOCK_FILE}" >&2
  exit 1
fi

parsed="$(python3 - "${LOCK_FILE}" <<'PY'
import sys, tomllib
with open(sys.argv[1], "rb") as f:
    cfg = tomllib.load(f)["data"]
print(cfg["repo"])
print(cfg["rev"])
for p in cfg["paths"]:
    print(p)
PY
)"

mapfile -t lines <<< "${parsed}"
REPO_URL="${lines[0]}"
TARGET_REV="${lines[1]}"
PATHS=("${lines[@]:2}")

if [[ -f "${REV_FILE}" ]] && [[ "$(cat "${REV_FILE}")" == "${TARGET_REV}" ]]; then
  echo "data/.local already at ${TARGET_REV} (no-op)"
  exit 0
fi

TMP_DIR="$(mktemp -d)"
STAGING_DIR="${DEST_DIR}.tmp.$$"
cleanup() {
  rm -rf "${TMP_DIR}" "${STAGING_DIR}"
}
trap cleanup EXIT

echo "Fetching ${REPO_URL} @ ${TARGET_REV}..."
git clone --filter=blob:none --no-checkout --sparse "${REPO_URL}" "${TMP_DIR}/repo"
git -C "${TMP_DIR}/repo" sparse-checkout set --no-cone "${PATHS[@]}"
git -C "${TMP_DIR}/repo" checkout --quiet "${TARGET_REV}"

mkdir -p "$(dirname "${DEST_DIR}")"
cp -a "${TMP_DIR}/repo" "${STAGING_DIR}"
rm -rf "${STAGING_DIR}/.git"
printf '%s\n' "${TARGET_REV}" > "${STAGING_DIR}/.rev"

rm -rf "${DEST_DIR}"
mv "${STAGING_DIR}" "${DEST_DIR}"
echo "Updated data/.local to ${TARGET_REV}"
