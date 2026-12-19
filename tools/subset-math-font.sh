#!/usr/bin/env bash
# Regenerates crates/nablab/assets/fonts/NablabMath-Regular.ttf (D-33).
#
# Source: STIX Two Math v2.13 b171 (SIL Open Font License 1.1), https://github.com/stipub/stixfonts
# The subset is a "Modified Version" under the OFL, so it is renamed ("Nablab Math") and ships with OFL.txt.
# Requires fonttools (`pip install fonttools`).
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
out="$here/crates/nablab/assets/fonts"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

curl -sSL -o "$tmp/src.ttf" \
  https://raw.githubusercontent.com/stipub/stixfonts/v2.13b171/fonts/static_ttf/STIXTwoMath-Regular.ttf
curl -sSL -o "$out/OFL.txt" https://raw.githubusercontent.com/stipub/stixfonts/v2.13b171/OFL.txt

# ASCII, a few Latin-1 symbols, Greek, math italic Latin/Greek (incl. U+210E ℎ), operators, delimiters.
unicodes="U+0020-007E,U+00A0,U+00B0,U+00B1,U+00B7,U+00D7,U+00F7,U+0391-03A9,U+03B1-03C9,U+03D1,U+03D5,U+03F5,\
U+1D434-1D467,U+210E,U+1D6E2-1D71B,U+2016,U+2026,U+2032,U+2033,U+2192,U+2202,U+2207,U+2208,U+220F,U+2211,\
U+2212,U+2213,U+221A,U+221B,U+221C,U+221E,U+222B,U+222C,U+222D,U+222E,U+222F,U+2248,U+2260,U+2264,U+2265,U+22C5,\
U+2308-230B,U+27E8,U+27E9,U+2223,\
U+2302,U+2699,U+26A0,U+21BA"
# The last line holds UI icons (⌂ ⚙ ⚠ ↺): egui's default fonts no longer include an emoji font.

pyftsubset "$tmp/src.ttf" --unicodes="$unicodes" --output-file="$tmp/sub.ttf" \
  --layout-features='' --no-hinting --name-IDs='*'

python3 -I - "$tmp/sub.ttf" "$out/NablabMath-Regular.ttf" <<'PY'
import sys
from fontTools.ttLib import TTFont
f = TTFont(sys.argv[1])
names = {1: "Nablab Math", 3: "Nablab Math Regular (subset of STIX Two Math 2.13 b171)",
         4: "Nablab Math Regular", 6: "NablabMath-Regular"}
for rec in f["name"].names:
    if rec.nameID in names:
        rec.string = names[rec.nameID]
f.save(sys.argv[2])
PY
ls -l "$out"
