#!/bin/zsh
# Runs what is in a DMG on this Mac: check-dmg.sh file.dmg
# With tiny test models, so it checks that the programs work here, not their answers.
set -euo pipefail
SHA=270cba1bd5109f42d03350f60406024560464db173c0e387d91f0426d3bd256d
TMP="$(mktemp -d)"
APP="$TMP/Put On Stack.app"
pids=()
trap 'kill $pids 2>/dev/null || true; rm -rf "$TMP"' EXIT

mount="$(hdiutil attach -nobrowse -readonly "$1" | grep -o '/Volumes/.*')"
ditto "$mount/Put On Stack.app" "$APP"
hdiutil detach -quiet "$mount"
codesign --verify --deep --strict "$APP"
echo "macOS $(sw_vers -productVersion)"

# wait_for <port> <pid>
wait_for() {
  for i in {1..240}; do
    curl -sf "http://127.0.0.1:$1/health" > /dev/null && return
    kill -0 "$2" || { cat "$TMP/log"; exit 1; }
    sleep 0.5
  done
  echo "no answer on port $1"; cat "$TMP/log"; exit 1
}

curl -sfL -o "$TMP/tiny.gguf" https://huggingface.co/ggml-org/models/resolve/main/tinyllamas/stories260K.gguf
echo "$SHA  $TMP/tiny.gguf" | shasum -a 256 -c - > /dev/null
"$APP/Contents/Helpers/llama-server" --list-devices
"$APP/Contents/Helpers/llama-server" --model "$TMP/tiny.gguf" -ngl 99 --host 127.0.0.1 --port 18811 > "$TMP/log" 2>&1 &
pids+=$!
wait_for 18811 $!
curl -sf http://127.0.0.1:18811/completion -d '{"prompt":"Once upon a time","n_predict":12,"temperature":0}' |
  python3 -c 'import json,sys; r=json.load(sys.stdin); assert r["tokens_predicted"] == 12, r; print("llama-server:", r["content"].strip())'

# whisper.cpp's own test model has random weights: loading it and answering is all it can do.
model="${0:A:h:h}/target/runtime/whisper.cpp/models/for-tests-ggml-tiny.bin"
[[ -f "$model" ]] || { model="$TMP/tiny.bin"
  curl -sfL -o "$model" "https://raw.githubusercontent.com/ggml-org/whisper.cpp/96ec4d9823e9d0211944172da35f9f29134af990/models/for-tests-ggml-tiny.bin"; }
python3 -c "import wave; w=wave.open('$TMP/a.wav','wb'); w.setparams((1,2,16000,0,'NONE','')); w.writeframes(bytes(64000))"
"$APP/Contents/Helpers/whisper-server" --model "$model" --host 127.0.0.1 --port 18812 > "$TMP/log" 2>&1 &
pids+=$!
wait_for 18812 $!
curl -sf http://127.0.0.1:18812/inference -F "file=@$TMP/a.wav" -F response_format=json | grep -q '"text"'
echo "whisper-server: answers"

# Not on a Mac where the app may be in use: it would only wake the running one.
if [[ -n "${CI:-}" ]]; then
  export HOME="$TMP/home"; mkdir -p "$HOME"
  "$APP/Contents/MacOS/putonstack" > "$TMP/log" 2>&1 &
  pids+=$!
  sleep 15
  kill -0 $! || { cat "$TMP/log"; exit 1; }
  [[ -s "$HOME/Library/Application Support/app.putonstack.dev/putonstack.sqlite" ]]
  echo "app: runs"
fi
