#!/usr/bin/env bash
# Records docs/media/demo.webp, which the README shows: the real zbspwm in a private river
# without a screen, in a container, so nothing of this computer can get into the picture.
# Needs docker and ffmpeg. Usage: dev/demo/record.sh
set -euo pipefail
cd "$(dirname "$0")/../.."

cargo build --quiet --release --locked --bins
docker build --quiet --tag zbspwm-demo - <dev/demo/Dockerfile >/dev/null
out=$(mktemp -d)
trap 'rm -r "$out"' EXIT
chmod 777 "$out"
timeout 90 docker run --rm --network none --cap-drop all --security-opt no-new-privileges \
	--volume "$PWD:/zbspwm:ro" --volume "$out:/out" --workdir /zbspwm \
	zbspwm-demo dev/demo/session.sh
# Kept for a look at the single pictures.
cp "$out/demo.mkv" target/demo.mkv
ffmpeg -v error -y -i "$out/demo.mkv" -vf "fps=20,scale=960:-1:flags=lanczos" \
	-c:v libwebp_anim -loop 0 -quality 60 -compression_level 6 docs/media/demo.webp
stat -c '%n: %s bytes' docs/media/demo.webp
