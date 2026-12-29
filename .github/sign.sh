#!/bin/bash
# 파일에 서명해 updates 브랜치에 둔다. 앱은 거기서 서명을 받아, 맞는 것만 스스로 설치한다. 파일을 릴리즈에 올리기 전에 부른다.
# 쓰는 법: .github/sign.sh <파일>
set -euo pipefail
[ -n "$UPDATE_KEY" ] || { echo "::warning::UPDATE_KEY가 없어 자동 업데이트에 쓸 서명을 만들지 않습니다."; exit 0; }
(umask 077; printf '%s\n' "$UPDATE_KEY" > "$RUNNER_TEMP/key.pem")
trap 'rm -f "$RUNNER_TEMP/key.pem"' EXIT
name=$(basename "$1").sig
(cd "$(dirname "$1")"; sha256sum "$(basename "$1")") > "$RUNNER_TEMP/line"
openssl dgst -sha256 -sign "$RUNNER_TEMP/key.pem" -out "$1.sig" "$RUNNER_TEMP/line"
# 앱에 넣은 공개 키와 맞지 않으면 여기서 멈춘다.
openssl dgst -sha256 -verify native/update.pem -signature "$1.sig" "$RUNNER_TEMP/line"
# 0.4.6까지의 앱은 릴리즈에 있는 서명만 읽는다. 이 버전만 릴리즈에도 올려, 옛 앱이 이것을 거쳐 오게 한다.
case $name in *_0.4.7_*) gh release upload "$GITHUB_REF_NAME" "$1.sig" --clobber ;; esac
sig=$(realpath "$1.sig")
at=$RUNNER_TEMP/updates
git config user.name "github-actions[bot]"
git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
# Windows와 Mac이 같은 때에 올리면 하나가 밀려나므로 다시 해 본다.
for n in 1 2 3 4 5 6; do
  git fetch -q --depth 1 origin updates
  git worktree add -q --detach --force "$at" FETCH_HEAD
  cp "$sig" "$at/$name"
  git -C "$at" add "$name"
  git -C "$at" diff --cached --quiet || git -C "$at" commit -qm "$name"
  new=$(git -C "$at" rev-parse HEAD)
  git worktree remove --force "$at"
  git push -q origin "$new:refs/heads/updates" && exit 0
  sleep "$n"
done
echo "::error::$name을 updates 브랜치에 올리지 못했습니다."
exit 1
