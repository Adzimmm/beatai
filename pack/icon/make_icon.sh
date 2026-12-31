#!/bin/zsh
# Makes BeatAI.icns, Assets.car and BeatAI.ico anew. Needs Xcode; the finished files are kept here, so packing BeatAI does not.
set -e
cd ${0:A:h}
T=$(mktemp -d); trap 'rm -rf $T' EXIT
python3 make_icon.py
TOOL="$(xcode-select -p)/../Applications/Icon Composer.app/Contents/Executables/ictool"
"$TOOL" BeatAI.icon --export-image --output-file $T/big.png --platform macOS --rendition Default --width 1024 --height 1024 --scale 1 >/dev/null 2>&1
swiftc -O ico.swift -o $T/ico && $T/ico $T/big.png BeatAI.ico
xcrun actool BeatAI.icon --compile $T --app-icon BeatAI --platform macosx --minimum-deployment-target 12.0 --target-device mac --output-partial-info-plist $T/partial.plist --output-format human-readable-text >/dev/null
cp $T/BeatAI.icns $T/Assets.car .
ls -la BeatAI.icns Assets.car BeatAI.ico
