#!/bin/sh
set -eu
cd "$TRUNK_STAGING_DIR"
wasm=$(ls ./*_bg.wasm)
glue="${wasm%_bg.wasm}.js"
size=$(($(wc -c < "$wasm")))
sed -e "s|\"./neuronify.js\"|\"$glue\"|" \
  -e "s|\"./neuronify_bg.wasm\"|\"$wasm\"|" \
  -e "s|^const WASM_SIZE = 0;|const WASM_SIZE = $size;|" \
  embed.js > embed.js.new
grep -q "\"$glue\"" embed.js.new && grep -q "\"$wasm\"" embed.js.new && grep -q "^const WASM_SIZE = $size;" embed.js.new || {
  echo "fill-in-embed.sh: found no file names or wasm size in embed.js to replace" >&2
  exit 1
}
mv embed.js.new embed.js
