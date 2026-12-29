#!/usr/bin/bash
set -euo pipefail
export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@b GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@b
cd /dati
rm -rf archivio
git init -q --template= archivio
cd archivio
echo uno > nota.txt
git add nota.txt
git commit -qm "Prima nota"
git --no-pager log --format=%s
