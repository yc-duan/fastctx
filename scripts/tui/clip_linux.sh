#!/bin/bash
# The clipboard reader on Linux against display servers of this script's
# own, never the session's (under WSLg its clipboard is the Windows
# desktop's): a private Xvfb with xclip, and a headless sway, which has the
# seat and data-control wl-clipboard needs. Needs Xvfb, xclip, sway and
# wl-clipboard; the probe is `examples/clip_probe.rs` built for Linux, the
# pictures what `clip_pictures.py` writes.
#   clip_linux.sh PROBE PICTURES OUT
set -uo pipefail
P=$1 CLIP=$2 OUT=$3
mkdir -p "$OUT"
keep() { [[ $1 == picture* ]] && mv "${1#picture }" "$OUT/$2.png" && echo "  kept as $2.png"; }
plain=(-u WAYLAND_DISPLAY -u DISPLAY -u SSH_CONNECTION -u SSH_TTY -u SSH_CLIENT)

Xvfb :99 -screen 0 320x240x24 -nolisten tcp > "$OUT/xvfb.log" 2>&1 &
XVFB=$!
sleep 1.5
x() { env "${plain[@]}" DISPLAY=:99 "$@"; }
r=$(x "$P"); echo "X empty: $r"
x xclip -selection clipboard -t image/png -i "$CLIP/tail.png"; sleep 0.5
r=$(x "$P"); echo "X image/png with a spare tail: $r"; keep "$r" x-png
x xclip -selection clipboard -t image/jpeg -i "$CLIP/photo.jpg"; sleep 0.5
r=$(x "$P"); echo "X image/jpeg: $r"; keep "$r" x-jpeg
echo "words only" | x xclip -selection clipboard; sleep 0.5
r=$(x "$P"); echo "X words only: $r"
r=$(x env PATH=/nonexistent "$P"); echo "X without xclip: $r"
kill $XVFB 2>/dev/null

RUNTIME=$(mktemp -d)
printf 'output HEADLESS-1 resolution 320x240\n' > "$RUNTIME/sway.conf"
env "${plain[@]}" XDG_RUNTIME_DIR="$RUNTIME" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
  sway -c "$RUNTIME/sway.conf" > "$OUT/sway.log" 2>&1 &
SWAY=$!
for _ in $(seq 1 30); do SOCK=$(ls "$RUNTIME" | grep -m1 '^wayland-[0-9]*$'); [ -n "$SOCK" ] && break; sleep 0.3; done
w() { env "${plain[@]}" XDG_RUNTIME_DIR="$RUNTIME" WAYLAND_DISPLAY="$SOCK" "$@"; }
r=$(w "$P"); echo "Wayland empty: $r"
w wl-copy --type image/png < "$CLIP/tail.png" & sleep 0.8
r=$(w "$P"); echo "Wayland image/png with a spare tail: $r"; keep "$r" wl-png
w wl-copy --type image/jpeg < "$CLIP/photo.jpg" & sleep 0.8
r=$(w "$P"); echo "Wayland image/jpeg: $r"; keep "$r" wl-jpeg
echo "words only" | w wl-copy & sleep 0.8
r=$(w "$P"); echo "Wayland words only: $r"
pkill -f wl-copy 2>/dev/null; kill $SWAY 2>/dev/null; sleep 0.5
rm -rf "$RUNTIME"

r=$(env "${plain[@]}" "$P"); echo "no display: $r"
r=$(env "${plain[@]}" DISPLAY=:99 SSH_CONNECTION="10.0.0.1 1 10.0.0.2 22" "$P"); echo "over SSH: $r"
