#!/bin/sh
# Builds `script.wasm`, the component that runs an agent's scripts, in the folder given, with its
# SHA-256 beside it. The packages are the ones `requirements.txt` pins by hash. Two builds of one
# source give two components, since componentize-py fixes the order of Python's sets as it builds.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
out=$(cd "$1" && pwd)
work=$(mktemp -d "$out/build.XXXXXX")
trap 'rm -rf "$work"' EXIT
uv venv --quiet --python 3.14 "$work/venv"
uv pip install --quiet --python "$work/venv" --require-hashes --only-binary :all: \
  --requirements "$here/requirements.txt"
mkdir "$work/zones"
cp -R "$work"/venv/lib/python3.14/site-packages/tzdata "$work/zones/"
cp "$here/runner.py" "$work/"
cd "$work"
venv/bin/componentize-py --wit-path "$here/script.wit" --world script \
  componentize --python-path . --python-path zones runner --output script.wasm
test -s script.wasm
if command -v sha256sum >/dev/null; then sum=sha256sum; else sum='shasum -a 256'; fi
$sum script.wasm | cut -c1-64 | tr -d '\n' >script.wasm.sha256
mv script.wasm script.wasm.sha256 "$out/"
