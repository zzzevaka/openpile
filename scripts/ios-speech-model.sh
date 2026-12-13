#!/bin/zsh
# The speech model that is part of the iPhone app, 574 MB and too big for the repository.
# ios-speech-model.sh: downloads it to ios/Models, once. ios-speech-model.sh <folder>: copies it
# there; run by Xcode with the folder of the app.
set -euo pipefail

NAME=ggml-large-v3-turbo-q5_0.bin
COMMIT=5359861c739e955e79d9a303bcbc70fb988958b1
SHA256=394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2
MODEL="${0:A:h:h}/ios/Models/$NAME"

if (( $# == 0 )); then
  [[ -f "$MODEL" ]] && exit
  mkdir -p "${MODEL:h}"
  curl -fL --progress-bar -o "$MODEL.part" "https://huggingface.co/ggerganov/whisper.cpp/resolve/$COMMIT/$NAME"
  [[ "$(shasum -a 256 "$MODEL.part" | cut -d' ' -f1)" == "$SHA256" ]] || { echo "the download is damaged" >&2; exit 1; }
  mv "$MODEL.part" "$MODEL"
elif [[ -f "$MODEL" ]]; then
  # A clone takes no time and no space; not again if it is there.
  [[ "$1/$NAME" -nt "$MODEL" || "$1/$NAME" -ef "$MODEL" ]] || cp -c "$MODEL" "$1/$NAME" 2>/dev/null || cp "$MODEL" "$1/$NAME"
elif [[ "${PLATFORM_NAME:-}" == iphonesimulator ]]; then
  echo "warning: no speech recognition, run zsh scripts/ios-speech-model.sh" # on GitHub it is not needed
else
  echo "error: no speech model, run: zsh scripts/ios-speech-model.sh" >&2
  exit 1
fi
