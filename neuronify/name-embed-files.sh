#!/bin/sh
set -eu
cd "$TRUNK_STAGING_DIR"
wasm=$(ls ./*_bg.wasm)
glue="${wasm%_bg.wasm}.js"
sed -e "s|\"./neuronify.js\"|\"$glue\"|" -e "s|\"./neuronify_bg.wasm\"|\"$wasm\"|" embed.js > embed.js.new
grep -q "\"$glue\"" embed.js.new && grep -q "\"$wasm\"" embed.js.new || {
  echo "name-embed-files.sh: found no file names in embed.js to replace" >&2
  exit 1
}
mv embed.js.new embed.js
