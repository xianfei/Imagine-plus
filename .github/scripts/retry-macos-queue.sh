#!/usr/bin/env bash
# GitHub only accepts reruns after completion. Dispatch a short, independent
# waiter on this branch, then recheck eligibility before requesting the rerun.
set -euo pipefail
repo="repos/$GITHUB_REPOSITORY"
skip() { echo "Skipping queue recovery: $*"; exit 0; }

if [[ -z "${RETRY_FOR:-}" ]]; then
  run=$GITHUB_RUN_ID
  attempt=$GITHUB_RUN_ATTEMPT
elif [[ "$RETRY_FOR" =~ ^([0-9]+)-([12])$ ]]; then
  run=${BASH_REMATCH[1]}
  attempt=${BASH_REMATCH[2]}
  [[ "$run" != "$GITHUB_RUN_ID" ]] || skip "self reference"
  for _ in {1..18}; do
    target=$(gh api "$repo/actions/runs/$run")
    jq -e --arg sha "$GITHUB_SHA" --arg branch "$GITHUB_REF_NAME" --argjson attempt "$attempt" '
      .path == ".github/workflows/ci.yml" and .head_sha == $sha and
      .head_branch == $branch and .run_attempt == $attempt and
      (.event == "push" or .event == "workflow_dispatch")
    ' <<< "$target" >/dev/null || skip "build has changed"
    [[ $(jq -r .status <<< "$target") == completed ]] && break
    sleep 5
  done
  jq -e '.status == "completed" and .conclusion == "failure"' <<< "$target" >/dev/null ||
    skip "original build did not finish with a failure"
else
  skip "invalid run and attempt"
fi

(( attempt < 3 )) || skip "retry limit"
jobs=$(gh api "$repo/actions/runs/$run/jobs?per_page=100")
# Only retry when every unsuccessful job is an unassigned macOS bundle.
candidates=$(jq -r '.jobs[] | select(.conclusion != "success" and .conclusion != "skipped")
  | select(.name != "queue-recovery")
  | if .conclusion == "cancelled" and (.runner_id // 0) == 0 and
       (.steps | length) == 0 and (.labels | index("xcode-27")) and
       (.name == "bundle (macos-aarch64)" or .name == "bundle (macos-x64)")
    then .id else "other" end' <<< "$jobs")
[[ -n "$candidates" && "$candidates" != *other* ]] || skip "unrelated result"
for id in $candidates; do
  gh api "$repo/check-runs/$id/annotations" |
    jq -e 'any(.[]; .message | contains("The job was not acquired by Runner of type hosted"))' >/dev/null ||
    skip "no hosted runner timeout on job $id"
done

head=$(gh api "$repo/git/ref/heads/$GITHUB_REF_NAME" --jq .object.sha)
[[ "$head" == "$GITHUB_SHA" ]] || skip "superseded commit"
if [[ -z "${RETRY_FOR:-}" ]]; then
  gh api --method POST "$repo/actions/workflows/ci.yml/dispatches" \
    -f "ref=$GITHUB_REF_NAME" -f "inputs[retry_for]=$run-$attempt"
else
  gh api --method POST "$repo/actions/runs/$run/rerun-failed-jobs"
fi
