#!/usr/bin/env bash
# Compiles the app's model on Linux and counts how often its screens would be drawn (README.md).
#
#   tools/app-on-linux/run.sh [PAST_TASKS]      default 200
#
# Exit code 0: it compiles and every count is within its limit.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
app="$here/../../Shell/App/Jarvis"
[ "$(uname -s)" = Linux ] || { echo "app-on-linux: on a Mac build the app itself (Shell/README.md)" >&2; exit 2; }
command -v swift >/dev/null || { echo "app-on-linux: swift is not in PATH (CONTRIBUTING.md, Set up)" >&2; exit 2; }

# The model as it is now, without the few views at the end of some of its files.
copied="$here/Sources/app/Copied"
rm -rf "$copied"
mkdir -p "$copied"
for file in "$app"/AppModel*.swift "$app"/PhoneTest/AppModel*.swift; do
  awk '/^(private )?struct [A-Za-z]+: (View|ViewModifier)/ { exit } { print }' "$file" > "$copied/$(basename "$file")"
done

# The sample workflows (`HeavyUse`) are scheduled in every third hour from one o'clock on. One that is
# due, or was missed in the last quarter of an hour, would start in the middle of the count: the
# check failed on Mondays, Wednesdays and Fridays at such hours. So here it is another hour.
for zone in Etc/UTC Etc/GMT-1 Etc/GMT-2; do
  hour="$(TZ="$zone" date +%-H)" minute="$(TZ="$zone" date +%-M)"
  case $((hour % 3)) in
    0) if [ "$minute" -lt 50 ]; then export TZ="$zone"; fi ;;
    2) if [ "$minute" -ge 50 ]; then export TZ="$zone"; fi ;;
  esac
done

cd "$here"
# SwiftPM looks for new files in this package only; the kit's are found when it plans anew.
touch Package.swift
swift build -c release --product app
data="$(mktemp -d)"
trap 'rm -rf "$data"' EXIT
export HOME="$data" XDG_DATA_HOME="$data"
failed=0
.build/release/app start "${1:-200}" || failed=1
.build/release/app "${1:-200}" || failed=1
exit $failed
