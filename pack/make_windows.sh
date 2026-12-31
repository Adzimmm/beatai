#!/bin/zsh
# Builds BeatAI for Windows (x64) on a Mac: dist/BeatAI-Setup-<version>.exe and a zip.
# The repo adzim-agent has to be beside this one: the Agent's panel and brain come from it.
# Needs: brew install zig makensis, and rustup target add x86_64-pc-windows-gnullvm
set -e
cd ${0:A:h:h}
T=x86_64-pc-windows-gnullvm
VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
W=$PWD/target/windows; rm -rf $W; mkdir -p $W/BeatAI dist
sed "s/@VERSION@/$VERSION/g; s/@COMMAS@/${VERSION//./,},0/g; s#@ICON@#$PWD/pack/icon/BeatAI.ico#; s#@MANIFEST@#$PWD/pack/windows/app.manifest#" pack/windows/app.rc.in > $W/app.rc
zig rc /fo $W/app.res $W/app.rc
zig cc -target x86_64-windows-gnu -O1 -fno-builtin -c pack/windows/zig-math.c -o $W/math.o
export BEATAI_RES=$W/app.res BEATAI_MATH=$W/math.o
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=$PWD/pack/windows/zig-link.sh
# no folder names of the computer it was built on inside the program
export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo/registry/src=crates --remap-path-prefix=$HOME=/build"
CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} cargo build --release --locked --target $T
cp target/$T/release/beatai.exe $W/BeatAI/BeatAI.exe
python3 pack/licences.py > $W/BeatAI/Licences.txt
pack/agent_files.sh $W/BeatAI
# uv gets Python for the Agent's brain the first time it is used; this version and no other
UV=0.14.0; UV_SUM=6f6a56ca3972fb9cee588969bb47ae8578c8a19e484eb3cb6bea3aeaca8f4646; UVEXE=target/uv-$UV/uv.exe
if [[ ! -f $UVEXE ]]; then
  mkdir -p ${UVEXE:h}
  curl -fsSL -o ${UVEXE:h}/uv.zip https://github.com/astral-sh/uv/releases/download/$UV/uv-x86_64-pc-windows-msvc.zip
  unzip -oqj ${UVEXE:h}/uv.zip uv.exe -d ${UVEXE:h}
fi
echo "$UV_SUM  $UVEXE" | shasum -a 256 -c -
mkdir -p $W/BeatAI/tools; cp $UVEXE $W/BeatAI/tools/
# without a language set, makensis stops with bad_alloc on a Mac
LC_ALL=en_US.UTF-8 makensis -V2 -DVERSION=$VERSION -DFROM=$W/BeatAI pack/windows/installer.nsi
rm -f dist/BeatAI-$VERSION-windows-x64.zip
(cd $W && zip -qr $OLDPWD/dist/BeatAI-$VERSION-windows-x64.zip BeatAI)
ls -la dist/BeatAI-Setup-$VERSION.exe dist/BeatAI-$VERSION-windows-x64.zip
