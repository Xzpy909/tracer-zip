# Releases and updates

Tracer Zip reads two files from the newest release on GitHub: `latest.json`, which describes the
version, and `latest.json.sig`, its signature. Only updates that are signed with our key are installed.

## Once: the signing key

The public half is in `public-key.txt`, and the secret half is only with the owner. If that file were
empty, Tracer Zip would not look for updates, and no release could be made. This is how to make a key,
for example in Git Bash, in a folder outside of the repository:

```sh
openssl genpkey -algorithm ed25519 -out tracer-zip-key.pem
openssl pkey -in tracer-zip-key.pem -pubout -outform DER | tail -c 32 | base64
```

1. The second command shows one short line, which is not secret. Put it into `public-key.txt`.
2. On GitHub, open Settings, Secrets and variables, Actions, and add a repository secret with the name
   `UPDATE_SIGNING_KEY`. Its value is the whole text of `tracer-zip-key.pem`.
3. Keep that file in a safe place, and never commit it. Without it, the copies that people have can never
   be updated again. Anyone who has it can make updates that they accept.

## Each release

1. Change `version` in `Cargo.toml`, and write `docs/releases/VERSION.md`. Its lines that start with
   `- ` are what people see in the program.
2. On GitHub, open Actions, Package, and run the workflow for `main`. It builds the installer, tries it on
   Windows, and makes a draft of the release.
3. Publish the draft. This also makes the tag, such as `v0.1.0`. All copies find the update within a day. Drafts and pre-releases are never offered.

## Trying updates without a release

A debug build can use another server and another key. `latest.sh` takes `PUBLIC_KEY`, a file with the
other public key, and `BASE`, the address of the folder with the installer. Then:

```sh
TRACER_ZIP_UPDATE_KEY="$(cat public.txt)" TRACER_ZIP_UPDATE_URL=http://127.0.0.1:8765/ \
TRACER_ZIP_UPDATE_KIND=installed TRACER_ZIP_DATA=/tmp/data cargo run
```

A release build ignores all of these.
