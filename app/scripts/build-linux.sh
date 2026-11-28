#!/bin/sh
# Builds the .deb; with --install (or `npm run build:linux --install`) also installs it.
set -e
INSTALL=""
for a in "$@"; do [ "$a" = "--install" ] && INSTALL=1; done
[ "$npm_config_install" = "true" ] && INSTALL=1

tauri build --bundles deb

if [ -n "$INSTALL" ]; then
  DEB=$(ls -t src-tauri/target/release/bundle/deb/*.deb | head -1)
  echo "Installing $DEB"
  sudo apt install -y --reinstall "./$DEB"
fi
