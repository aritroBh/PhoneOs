#!/usr/bin/env bash
# Fetches the report of the phone test (docs/PHONE-TEST.md) from the iPhone connected to this Mac,
# and prints which defaults it changes. The other way to send it is Share in Jarvis itself.
#
#   scripts/phone-test-report.sh [--device NAME] [--bundle-id ID] [--out FILE] [--all]
#
#   --device NAME    which iPhone, by name or UDID, when more than one is connected
#   --bundle-id ID   the id Jarvis is installed under (default: the one install-on-iphone.sh keeps)
#   --out FILE       where the report goes (default: Shell/build/phone-test/report.txt)
#   --all            also say why a question has no answer
#
# It copies this one file out of Jarvis's own folder and changes nothing on the iPhone. The script
# sends the report to nobody.
#
# Written for bash 3.2 (the macOS system bash).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
shell="$(dirname "$here")"
folder="$shell/build/phone-test"
# PhoneTestStore.reportName, in the app's Documents folder.
source="Documents/jarvis-phone-test.txt"
tab=$'\t'

wanted_device="" bundle_id="" out="$folder/report.txt" options=()

stop() { printf 'Stopped: %s\nWhat to do: %s\n' "$1" "$2" >&2; exit 1; }
usage_error() { echo "phone-test-report: $* (see --help)" >&2; exit 2; }

while [ "$#" -gt 0 ]; do
  case "$1" in
    --device) [ "$#" -ge 2 ] || usage_error "--device needs a name"; wanted_device="$2"; shift 2 ;;
    --bundle-id) [ "$#" -ge 2 ] || usage_error "--bundle-id needs an id"; bundle_id="$2"; shift 2 ;;
    --out) [ "$#" -ge 2 ] || usage_error "--out needs a file"; out="$2"; shift 2 ;;
    --all) options=(--all); shift ;;
    -h|--help) awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) usage_error "unknown argument: $1" ;;
  esac
done

[ "$(uname -s)" = Darwin ] || stop "this is not a Mac." "Share the report from Jarvis, then: python3 Shell/scripts/phone-test-report.py FILE"

bundle_id="${bundle_id:-$(python3 -I "$here/lib/iphone.py" setting "$shell/Config/Local.xcconfig" JARVIS_BUNDLE_ID)}"
[ -n "$bundle_id" ] || stop "it is not known under which id Jarvis was installed from this Mac." "Say it: --bundle-id ID"

mkdir -p "$folder" "$(dirname "$out")"
xcrun devicectl list devices --timeout 10 --json-output "$folder/devices.json" > "$folder/devices.log" 2>&1 \
  || stop "Xcode could not list the connected devices." "Unplug the iPhone and connect it again. Log: $folder/devices.log"

udid="" name="" count=0 names=""
while IFS="$tab" read -r state id its_name _; do
  [ "$state" = ready ] || continue
  names="$names \"$its_name\""
  if [ -z "$wanted_device" ] || [ "$wanted_device" = "$its_name" ] || [ "$wanted_device" = "$id" ]; then
    udid="$id" name="$its_name" count=$((count + 1))
  fi
done < <(python3 -I "$here/lib/iphone.py" phones "$folder/devices.json")
if [ "$count" -eq 0 ]; then
  if [ -n "$wanted_device" ]; then stop "no iPhone called \"$wanted_device\" is connected." "Connected:${names:- none}."; fi
  stop "no iPhone is connected." "Connect it with a cable, unlock it, and tap Trust when it asks."
fi
[ "$count" -eq 1 ] || stop "more than one iPhone is connected:$names." "Say which one: --device \"NAME\""

# Into a new file first: an older report must not pass for this one when the copy fails.
new="$out.new"
rm -f "$new"
if ! xcrun devicectl device copy from --device "$udid" --domain-type appDataContainer --domain-identifier "$bundle_id" \
     --source "$source" --destination "$new" > "$folder/copy.log" 2>&1 || [ ! -s "$new" ]; then
  stop "there is no report to fetch from $name." \
       "Unlock the iPhone. In Jarvis, Control > Phone test shows whether a test has ended. Is Jarvis installed as $bundle_id? Log: $folder/copy.log"
fi
mv "$new" "$out"
printf 'The report of %s is in %s\n\n' "$name" "$out"
python3 -I "$here/phone-test-report.py" ${options[@]+"${options[@]}"} "$out"
