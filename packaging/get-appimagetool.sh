#!/bin/bash
# Download the AppImage tool and runtime (fixed versions, checked) into $1; print the tool's path.
set -euo pipefail
cd "$1"
base=https://github.com/AppImage
curl -sSfL -o appimagetool "$base/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
curl -sSfL -o runtime "$base/type2-runtime/releases/download/20251108/runtime-x86_64"
sha256sum --quiet -c >&2 <<'S'
ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  appimagetool
2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime
S
chmod +x appimagetool
echo "$PWD/appimagetool"
