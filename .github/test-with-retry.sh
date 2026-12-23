#!/bin/bash
# Runs the tests, then runs any test target that failed once more. The hosted Intel Macs are slow
# enough that tests with time limits fail at random. A target that fails twice fails the job, and
# every first failure is reported as a warning on the run.
set -uo pipefail

log=$(mktemp)
cargo +1.99.1 test --locked --no-fail-fast 2>&1 | tee "$log" && exit 0

# Cargo ends with "error: N target(s) failed:" and one indented `--lib` or `--test name` per line.
targets=$(sed -n '/targets* failed:$/,$p' "$log" | sed -n 's/^ *`\(-.*\)`$/\1/p')
if [ -z "$targets" ]; then
  echo "::error::The tests did not build or run, so there is nothing to retry."
  exit 1
fi

names=$(grep -oE '^test [^ ]+ \.\.\. FAILED' "$log" | cut -d' ' -f2 | sort -u | tr '\n' ' ')
echo "::warning title=Tests failed on the first try::${names:-no test named }in $(echo $targets)"

failed=0
while read -r target; do
  echo "Retrying $target"
  # Word splitting is wanted: a target is a flag and sometimes a name.
  # shellcheck disable=SC2086
  cargo +1.99.1 test --locked $target </dev/null || failed=1
done <<<"$targets"
exit $failed
