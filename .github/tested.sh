#!/bin/bash
# 이 커밋을 이미 빌드해 확인까지 통과한 파일을 out/에 받는다. 없으면 실패로 끝나고, 그러면 새로 빌드한다.
# 쓰는 법: .github/tested.sh <작업 파일> <묶음 이름>
set -euo pipefail
api="repos/$GITHUB_REPOSITORY/actions"
for run in $(gh api "$api/workflows/$1/runs?head_sha=$GITHUB_SHA&event=push&per_page=50" --jq '.workflow_runs[].id'); do
  # 묶음은 확인이 틀려도 올라가므로 빌드 작업이 끝까지 통과했는지 본다.
  ok=$(gh api "$api/runs/$run/jobs" --jq '[.jobs[] | select(.name == "build")][0].conclusion')
  [ "$ok" = success ] || continue
  id=$(gh api "$api/runs/$run/artifacts?name=$2" --jq '[.artifacts[] | select(.expired | not)][0].id // empty')
  [ -n "$id" ] || continue
  gh api "$api/artifacts/$id/zip" > tested.zip
  unzip -q tested.zip -d out
  echo "$run에서 확인을 통과한 파일을 씁니다."
  exit 0
done
echo "이 커밋으로 확인을 통과한 파일이 없어 새로 빌드합니다."
exit 1
