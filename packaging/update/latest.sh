#!/bin/sh
# Writes latest.json and latest.json.sig, which tell Tracer Zip about a new version.
#
#   packaging/update/latest.sh VERSION FOLDER KEY
#
# FOLDER has the installer, and gets the two files. KEY is the file with the secret half of the
# signing key. The news in the program are the lines of docs/releases/VERSION.md that start with "- ".
set -eu

version=${1:?"usage: latest.sh VERSION FOLDER KEY"}
folder=${2:?"usage: latest.sh VERSION FOLDER KEY"}
key=${3:?"usage: latest.sh VERSION FOLDER KEY"}
root=$(cd "$(dirname "$0")/../.." && pwd)

# With another key, no copy of the program would ever accept this.
public=$(openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | base64)
if [ "$public" != "$(tr -d '[:space:]' < "${PUBLIC_KEY:-$root/packaging/update/public-key.txt}")" ]; then
    echo "The signing key does not belong to packaging/update/public-key.txt." >&2
    exit 1
fi

python3 - "$version" "$folder" "$root/docs/releases/$version.md" <<'PY'
import datetime, hashlib, json, os, sys

version, folder, notes = sys.argv[1:]
name = f"tracer-zip-{version}-setup.exe"
with open(os.path.join(folder, name), "rb") as f:
    setup = f.read()
with open(notes, encoding="utf-8") as f:
    notes = [line[2:].strip() for line in f if line.startswith("- ")]
base = os.environ.get("BASE", f"https://github.com/Xzpy909/tracer-zip/releases/download/v{version}/")
release = {
    "version": version,
    "date": datetime.date.today().isoformat(),
    "notes": notes,
    "windows": {
        "url": base + name,
        "size": len(setup),
        "sha256": hashlib.sha256(setup).hexdigest(),
    },
}
with open(os.path.join(folder, "latest.json"), "w", encoding="utf-8") as f:
    json.dump(release, f, indent=1)
PY

openssl pkeyutl -sign -inkey "$key" -rawin -in "$folder/latest.json" | base64 -w0 > "$folder/latest.json.sig"
