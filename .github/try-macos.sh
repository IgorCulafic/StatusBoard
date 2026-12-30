#!/usr/bin/env bash
# Run by the build: draw a frame, open the window, then close it with --quit.
set -euo pipefail

mkdir -p shots "$HOME/.statusboard"
echo '{"demo": true}' > "$HOME/.statusboard/config.json"
target/release/statusboard --render shots/render.png

target/release/statusboard &
app=$!
sleep 10
# The build machine may not allow screenshots; the render above still shows the drawing.
screencapture -x shots/window.png || echo "no screenshot"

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
