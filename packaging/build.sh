#!/bin/sh
# Makes the installer for Windows, also on Linux. It needs makensis (NSIS 3) and cargo-about.
#
#   packaging/build.sh path/to/tracer-zip.exe path/to/tracer_zip_menu.dll
#
# The result is target/package/tracer-zip-VERSION-setup.exe.
set -eu

usage="usage: build.sh path/to/tracer-zip.exe path/to/tracer_zip_menu.dll"
exe=$(realpath "${1:?$usage}")
menu=$(realpath "${2:?$usage}")
root=$(cd "$(dirname "$0")/.." && pwd)
out="$root/target/package"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1)
mkdir -p "$out"

licenses="$out/Licenses.txt"
cargo about generate --manifest-path "$root/Cargo.toml" --locked --fail \
    --workspace -c "$root/packaging/about.toml" "$root/packaging/about.hbs" -o "$out/libraries.txt"
{
    printf 'Tracer Zip is licensed under either of the MIT license or the Apache License, Version 2.0, at your option.\n'
    for license in MIT APACHE; do
        printf '\n%s\n\n' "---- Tracer Zip, LICENSE-$license ----"
        cat "$root/LICENSE-$license"
    done
    printf '\n\n'
    cat "$out/libraries.txt"
} > "$licenses"
for font in OpenSans JetBrainsMono; do
    printf '\n%s\n\n' "---- The font $font ----" >> "$licenses"
    cat "$root/assets/fonts/$font-OFL.txt" >> "$licenses"
done
printf '\n%s\n\n' "---- Membrane, for parts of the updater and the installer ----" >> "$licenses"
cat "$root/packaging/update/Membrane-MIT.txt" >> "$licenses"

setup="$out/tracer-zip-$version-setup.exe"
makensis -V2 -WX -DVERSION="$version" -DPROGRAM="$exe" -DMENU_LIBRARY="$menu" -DLICENSES="$licenses" -DOUTFILE="$setup" \
    "$root/packaging/windows/tracer-zip.nsi"
echo "$setup"
