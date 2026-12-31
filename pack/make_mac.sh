#!/bin/zsh
# Builds BeatAI for the Mac (Apple silicon): dist/BeatAI.app, dist/BeatAI-<version>.dmg, and the zip for AI Suite.
# The repo adzim-agent has to be beside this one: the Agent's panel and brain come from it.
#   pack/make_mac.sh [--skip-build]
# Signed ad hoc, so another Mac asks before it opens it the first time.
set -e
cd ${0:A:h:h}
VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
if [[ $1 != --skip-build ]]; then
  # no folder names of the computer it was built on inside the program
  export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo/registry/src=crates --remap-path-prefix=$HOME=/build" MACOSX_DEPLOYMENT_TARGET=12.0
  CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} cargo build --release --locked
fi
APP=dist/BeatAI.app; rm -rf $APP; mkdir -p $APP/Contents/{MacOS,Resources}
cp target/release/beatai $APP/Contents/MacOS/BeatAI
cp pack/icon/{BeatAI.icns,Assets.car} $APP/Contents/Resources/
pack/agent_files.sh $APP/Contents/Resources
python3 pack/licences.py > $APP/Contents/Resources/Licences.txt
sed "s/@VERSION@/$VERSION/" pack/mac/Info.plist.in > $APP/Contents/Info.plist
plutil -lint -s $APP/Contents/Info.plist
printf 'APPL????' > $APP/Contents/PkgInfo
xattr -cr $APP
codesign --force --sign - $APP
codesign --verify --strict $APP

# the disk image: the app beside the Applications folder
T=$(mktemp -d); trap 'rm -rf $T' EXIT
mkdir $T/root; ditto $APP $T/root/BeatAI.app; ln -s /Applications $T/root/Applications
python3 pack/mac/window.py $T/root/.DS_Store
hdiutil create -quiet -srcfolder $T/root -volname BeatAI -fs HFS+ -format ULFO $T/BeatAI.dmg
hdiutil verify -quiet $T/BeatAI.dmg
mv -f $T/BeatAI.dmg dist/BeatAI-$VERSION.dmg
ls -la dist/BeatAI-$VERSION.dmg

# the same app for AI Suite, which installs it from a zip; its entry in the list is beside it
python3 pack/mac/suite_zip.py $APP dist/installer
