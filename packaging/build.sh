#!/bin/sh
# Makes the installer for Windows, also on Linux. It needs makensis (NSIS 3) and cargo-about.
#
#   packaging/build.sh path/to/tracer-zip.exe
#
# The result is target/package/tracer-zip-VERSION-setup.exe.
set -eu

exe=$(realpath "${1:?"usage: build.sh path/to/tracer-zip.exe"}")
root=$(cd "$(dirname "$0")/.." && pwd)
out="$root/target/package"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
mkdir -p "$out"

licenses="$out/Licenses.txt"
cargo about generate --manifest-path "$root/Cargo.toml" --locked --fail \
    -c "$root/packaging/about.toml" "$root/packaging/about.hbs" -o "$licenses"
for font in OpenSans JetBrainsMono; do
    printf '\n%s\n\n' "---- The font $font ----" >> "$licenses"
    cat "$root/assets/fonts/$font-OFL.txt" >> "$licenses"
done

setup="$out/tracer-zip-$version-setup.exe"
makensis -V2 -WX -DVERSION="$version" -DPROGRAM="$exe" -DLICENSES="$licenses" -DOUTFILE="$setup" \
    "$root/packaging/windows/tracer-zip.nsi"
echo "$setup"
