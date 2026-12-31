#!/bin/zsh
# The Agent's folder for a build, `adzim`, in the form AI Suite knows: pack/agent_files.sh <where the folder goes>
set -e
TO=${1:A}/adzim
cd ${0:A:h:h}
BRAIN=../adzim-agent/brain
rm -rf $TO; mkdir -p $TO
rsync -a --exclude tests --exclude __pycache__ --exclude .DS_Store $BRAIN/ $TO/
cp pack/agent/BEATAI.md pack/icon/icon.png $TO/
cp pack/icon/BeatAI.ico $TO/icon.ico
VERSION=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
printf '{"version": "%s", "commit": "%s", "built": "%s", "app_name": "BeatAI", "port": 0, "engine": "BeatAI.exe"}\n' \
  $VERSION $(git rev-parse HEAD) $(date -u +%Y-%m-%dT%H:%M:%SZ) > $TO/build.json
