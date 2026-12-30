#!/usr/bin/env bash
# Run under a virtual screen by the build: the window opens, the menu opens, a
# second copy does not stay, and --quit closes the first.
set -euo pipefail

openbox &
sleep 2
target/release/statusboard &
app=$!
sleep 8
import -window root shots/window.png

xdotool mousemove 900 60 click 3
sleep 2
import -window root shots/menu.png
xdotool key Escape

# Starting it again only shows the one running.
timeout 10 target/release/statusboard

target/release/statusboard --quit
for _ in $(seq 20); do
    kill -0 "$app" 2>/dev/null || break
    sleep 0.5
done
if kill -0 "$app" 2>/dev/null; then
    echo "--quit did not close it"
    kill "$app"
    exit 1
fi
wait "$app"
if [ -f "$HOME/.statusboard/crash.txt" ]; then
    cat "$HOME/.statusboard/crash.txt"
    exit 1
fi
