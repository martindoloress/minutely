#!/bin/sh
# Check who `notes clues` names in the made-up calls, several times each.
# Usage: eval/clues.sh [runs] [model] [name...]   (defaults: 10, haiku, all of them)
# eval/clues/<name>.names.json has who it should name; its transcript and invite list are
# next to it or in eval/transcripts/. A wrong name fails; a missing one is only counted.
set -e
cd "$(dirname "$0")/.."
runs=${1:-10}
model=${2:-haiku}
if [ $# -ge 2 ]; then shift 2; else shift $#; fi
(cd capture && swift build -q)
exec python3 - "$runs" "$model" "$@" <<'PY'
import concurrent.futures, glob, json, os, shutil, subprocess, sys, tempfile
runs, model, only = int(sys.argv[1]), sys.argv[2], sys.argv[3:]
env = dict(os.environ, MINUTELY_USER_NAME="Martin")

def once(name):
    with tempfile.TemporaryDirectory() as session:
        for ext, to in ((".txt", "transcript.txt"), (".event.json", "event.json")):
            for folder in ("eval/clues", "eval/transcripts"):
                if os.path.exists(f"{folder}/{name}{ext}"):
                    shutil.copy(f"{folder}/{name}{ext}", f"{session}/{to}")
                    break
        out = subprocess.run(["capture/.build/debug/notes", "clues", session, "--model", model, "--json"], capture_output=True, text=True, env=env)
        return json.loads(out.stdout.strip().splitlines()[-1])

wrong = failed = 0
with concurrent.futures.ThreadPoolExecutor(4) as pool:
    for path in sorted(glob.glob("eval/clues/*.names.json")):
        name = os.path.basename(path)[:-len(".names.json")]
        if only and not any(name.startswith(o) for o in only):
            continue
        want = json.load(open(path))
        results = list(pool.map(once, [name] * runs))
        good = [r for r in results if r["ok"]]
        bad = [r for r in good if any(want.get(v) != n for v, n in r["names"].items())]
        full = sum(r["names"] == want for r in good)
        wrong += len(bad)
        failed += runs - len(good)
        print(f"{name}: {full}/{runs} as expected, {len(bad)} with a wrong name, {runs - len(good)} failed")
        for r in bad:
            print("   ", json.dumps(r))
        for r in good:
            if r not in bad and r["names"] != want:
                print("    missed:", json.dumps(r))
        for r in results:
            if not r["ok"]:
                print("   ", r["error"])
sys.exit(1 if wrong or failed else 0)
PY
