#!/usr/bin/env bash
# Block until every named package@version is actually resolvable from the
# registry.
#
# npm's publish endpoint returns before the new version is visible everywhere.
# The root package's `optionalDependencies` name the platform packages, so
# publishing it into that window produces a release that installs *sometimes* —
# whoever resolves against a replica that has not caught up gets a package whose
# native dependency does not exist yet, and npm skips optional dependencies
# silently, so the failure surfaces later as "cannot find the addon".
#
# Usage: await-npm-availability.sh <version> <package>...
set -euo pipefail

version="${1:?usage: await-npm-availability.sh <version> <package>...}"
shift
packages=("$@")
[ "${#packages[@]}" -gt 0 ] || { echo "error: no packages given" >&2; exit 1; }

# One propagation window for the whole release. Leave time in the 20-minute
# publish job for the uploads themselves and the final root publish.
max_attempts="${NPM_AVAILABILITY_ATTEMPTS:-90}"
delay="${NPM_AVAILABILITY_DELAY:-10}"
start=$SECONDS
deadline=$((start + 900))
pending=("${packages[@]}")

for ((attempt = 1; attempt <= max_attempts && SECONDS < deadline; attempt++)); do
  retry=()
  for pkg in "${pending[@]}"; do
    remaining=$((deadline - SECONDS))
    if ((remaining <= 0)); then
      retry+=("$pkg")
      continue
    fi
    # Revalidate cached metadata. Retry here, not inside npm, so a registry
    # error on one platform cannot stall every other platform's check.
    if ((remaining > 10)); then remaining=10; fi
    if output=$(npm view "$pkg@$version" version --prefer-online --fetch-retries=0 \
        --fetch-timeout="$((remaining * 1000))" --loglevel=error 2>&1); then
      if [[ "$output" == "$version" ]]; then
        echo "$pkg@$version available after $((SECONDS - start))s"
        continue
      fi
      reason='unexpected version'
    else
      reason="npm exit $?"
      # Do not send arbitrary registry responses or npm config to CI logs.
      if [[ "$output" =~ npm\ (error|ERR!)\ code\ ([A-Z0-9_]+) ]]; then
        reason="${BASH_REMATCH[2]}"
      fi
    fi
    echo "attempt $attempt: waiting for $pkg@$version ($reason)"
    retry+=("$pkg")
  done
  if ((${#retry[@]} == 0)); then
    echo "all ${#packages[@]} package(s) resolvable at $version"
    exit 0
  fi
  pending=("${retry[@]}")
  remaining=$((deadline - SECONDS))
  if ((attempt >= max_attempts || remaining <= 0)); then break; fi
  sleep "$((delay < remaining ? delay : remaining))"
done

echo "error: still not resolvable at $version after $((SECONDS - start))s: ${pending[*]}" >&2
exit 1
