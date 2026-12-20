#!/usr/bin/env bash
# Copies the game assets into a slimmer folder for mobile builds.
#
#   tools/prepare-assets.sh <path to FNF-AyanamiEngine/assets> <output folder>
#
# Dropped: .mp3 files (every one has an .ogg twin, which the game prefers) and
# the cutscene videos (not supported by this port). That removes about half of
# the 543 MB of the original asset folder.
set -euo pipefail

if [ "$#" -ne 2 ]; then
    echo "usage: $0 <assets source> <output folder>" >&2
    exit 2
fi
src="$1"
dst="$2"
[ -d "$src/shared" ] || { echo "error: '$src' does not look like the assets folder (no shared/)" >&2; exit 1; }

rm -rf "$dst"
mkdir -p "$dst"
# tar is available everywhere (rsync is not).
(cd "$src" && tar -cf - \
    --exclude='*.mp3' --exclude='*.mp4' --exclude='*.webm' --exclude='videos' .) | (cd "$dst" && tar -xf -)
du -sh "$dst"
