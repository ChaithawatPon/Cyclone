#!/usr/bin/env zsh
# Runs the whole test suite three times in a row. Passes only if all three runs pass, so a flaky test cannot hide.
# Then lists every check that was skipped because a tool is missing: a skipped check is not a pass.
set -uo pipefail
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
cd "$(cd "$(dirname "$0")/.." && pwd)"

log="$(mktemp -t cyclone-3x)"
failed=0
for run in 1 2 3; do
  if cargo test -- --nocapture >> "$log" 2>&1; then
    echo "run $run: pass"
  else
    echo "run $run: FAIL"
    failed=1
  fi
done

echo "--- skipped checks (a missing tool) ---"
grep -h '^skipped' "$log" | sort -u || true
[[ -z "$(grep -h '^skipped' "$log")" ]] && echo "(none)"

if (( failed )); then
  echo "FAIL: at least one run failed. Full output: $log"
  exit 1
fi
echo "PASS: three clean runs in a row"
rm -f "$log"
