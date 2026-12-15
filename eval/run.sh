#!/bin/sh
# Run every synthetic transcript through `notes summarise`.
# Usage: eval/run.sh [model] [template] [name...]   (defaults: sonnet, default, all of them)
# A transcript's <name>.bullets.md and <name>.event.json (the calendar meeting) go with it.
# Results go to eval/results/<template>-<model>/ (git-ignored). Check them against eval/checklist.md.
set -e
cd "$(dirname "$0")/.."
model=${1:-sonnet}
template=${2:-default}
if [ $# -ge 2 ]; then shift 2; else shift $#; fi
(cd capture && swift build -q)
notes=capture/.build/debug/notes
out=eval/results/$template-$model
work=$(mktemp -d)
mkdir -p "$out"
for t in eval/transcripts/*.txt; do
  name=$(basename "$t" .txt)
  if [ $# -gt 0 ]; then
    want=no
    for n in "$@"; do case "$name" in "$n"*) want=yes ;; esac; done
    [ $want = yes ] || continue
  fi
  session="$work/2026-12-15_100000"
  rm -rf "$session"; mkdir -p "$session"
  cp "$t" "$session/transcript.txt"
  [ -f "eval/transcripts/$name.bullets.md" ] && cp "eval/transcripts/$name.bullets.md" "$session/bullets.md"
  [ -f "eval/transcripts/$name.event.json" ] && cp "eval/transcripts/$name.event.json" "$session/event.json"
  echo "== $name"
  MINUTELY_NOTES_DIR="$work/notes" "$notes" summarise "$session" --model "$model" --template "$template" >/dev/null
  cp "$session/notes.md" "$out/$name.md"
  python3 -c "import json,sys; d=json.load(open(sys.argv[1])); o=d['output']; print(d['seconds'], o.get('total_cost_usd'), o.get('usage',{}).get('output_tokens'))" "$session/claude.json" > "$out/$name.stats"
done
rm -rf "$work"
echo "Results in $out"
