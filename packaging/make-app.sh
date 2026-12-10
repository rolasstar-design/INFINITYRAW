#!/usr/bin/env bash
set -euo pipefail
APP="dist/Revelador.app"
BIN="target/x86_64-apple-darwin/release/revelador"

rm -rf dist
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/revelador"
cp packaging/Info.plist "$APP/Contents/Info.plist"
codesign --force --deep --sign - "$APP"   # firma ad-hoc
