#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

binary=$1
export LDAI_OUTPUT=$2 APPIMAGE_EXTRACT_AND_RUN=1
curl -fL --retry 3 -o linuxdeploy.AppImage "https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-$(uname -m).AppImage"
chmod +x linuxdeploy.AppImage
mkdir -p dist AppDir/usr/share/mime/packages AppDir/usr/share/licenses/mothref
cp packaging/linux/org.mothref.MothRef.xml AppDir/usr/share/mime/packages/
cp LICENSE THIRD_PARTY.md crates/moth-ui/fonts/LICENSE-*.txt AppDir/usr/share/licenses/mothref/
cp third_party/rav1d/COPYING AppDir/usr/share/licenses/mothref/LICENSE-rav1d.txt
cp docs/assets/icon/mothref-icon-512.png org.mothref.MothRef.png
desktop-file-validate packaging/linux/org.mothref.MothRef.desktop
libdir="/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
# Winit loads these with dlopen, so ELF dependency discovery misses them.
./linuxdeploy.AppImage --appdir AppDir --executable "$binary" \
  --desktop-file packaging/linux/org.mothref.MothRef.desktop --icon-file org.mothref.MothRef.png \
  --library "$libdir/libxkbcommon-x11.so.0" --library "$libdir/libXcursor.so.1" \
  --library "$libdir/libXi.so.6" --library "$libdir/libXrandr.so.2" --output appimage
mv "$LDAI_OUTPUT" dist/
"dist/$LDAI_OUTPUT" --help
