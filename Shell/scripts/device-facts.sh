#!/usr/bin/env bash
# Prints what this Mac says about putting Jarvis on an iPhone and starting its runner there:
# the options of `devicectl` that install-on-iphone.sh uses and the fields of its device list,
# the test libraries inside the developer disk image (the runner loads them from the phone, not
# from its own package), and what the built runner links against. It changes nothing and needs no
# phone. Names and numbers of your devices are not printed.
#
#   scripts/device-facts.sh [PRODUCTS_DIR]
#
#   PRODUCTS_DIR   where JarvisRunner-Runner.app was built (default: where install-on-iphone.sh
#                  builds it; when it did not, where device-build.sh does)
#
# Used by CI (.github/workflows/ios-build.yml), and worth sending along when an installation
# fails. Every part is best effort: a missing tool or file is said and skipped.
#
# Written for bash 3.2 (the macOS system bash).
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
shell="$(dirname "$here")"
products="${1:-}"
for folder in iphone/DerivedData DerivedData-device; do
  if [ -n "$products" ]; then break; fi
  if [ -d "$shell/build/$folder/Build/Products/Release-iphoneos/JarvisRunner-Runner.app" ]; then products="$shell/build/$folder/Build/Products/Release-iphoneos"; fi
done
products="${products:-$shell/build/iphone/DerivedData/Build/Products/Release-iphoneos}"

[ "$(uname -s)" = "Darwin" ] || { echo "device-facts: macOS only (needs Xcode)" >&2; exit 2; }

group() { if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::group::$*"; else echo "== $* =="; fi; }
endgroup() { if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::endgroup::"; fi; }

group "tools"
sw_vers
xcodebuild -version
xcrun devicectl --version
# install-on-iphone.sh needs both; a new Mac has them from Xcode or not at all.
for tool in python3 git; do echo "$tool: $(xcrun -f "$tool" 2>&1 | head -n 1)"; done
endgroup

group "room a build takes"
for folder in "$shell/build" "$shell/../core/target" "$HOME/.rustup" "$HOME/.cargo"; do
  [ -d "$folder" ] && echo "$(du -sh "$folder" 2>/dev/null | cut -f1) $(basename "$folder")"
done
endgroup

for command in "list devices" "device install app" "device process launch" "device process terminate" \
               "device info details" "device info apps" "device info processes" "device info lockState" \
               "device info ddiServices" "manage pair"; do
  group "devicectl $command --help"
  # Unquoted on purpose: the words of the subcommand are separate arguments.
  # shellcheck disable=SC2086
  xcrun devicectl $command --help 2>&1
  endgroup
done

group "devicectl list devices: the fields of its JSON"
list="$(mktemp)"
if xcrun devicectl list devices --timeout 20 --json-output "$list" >/dev/null 2>&1; then
  python3 -I "$here/lib/iphone.py" layout "$list"
else
  echo "the list could not be read"
fi
rm -f "$list"
endgroup

group "developer disk image: which test libraries the phone gets"
found=0
for folder in /Library/Developer/DeveloperDiskImages /Library/Developer/CoreDevice \
              "$HOME/Library/Developer/DeveloperDiskImages" "$HOME/Library/Developer/CoreDevice"; do
  [ -d "$folder" ] || continue
  echo "-- $folder"
  find "$folder" -maxdepth 5 \( -name '*.dmg' -o -name '*.plist' -o -type d \) 2>/dev/null | head -n 60
  while IFS= read -r image; do
    [ -n "$image" ] || continue
    mount="$(mktemp -d)"
    echo "-- $image"
    if hdiutil attach -nobrowse -readonly -mountpoint "$mount" "$image" >/dev/null 2>&1; then
      # The outer image holds the files meant for the phone in inner images.
      find "$mount" -maxdepth 4 -name '*.dmg' -print 2>/dev/null | while IFS= read -r inner; do
        inner_mount="$(mktemp -d)"
        echo "-- inner image $(basename "$inner")"
        if hdiutil attach -nobrowse -readonly -mountpoint "$inner_mount" "$inner" >/dev/null 2>&1; then
          find "$inner_mount" \( -iname '*XCTest*' -o -iname '*XCUI*' -o -iname '*XCTAuto*' -o -iname 'Testing.framework' \
            -o -iname '*TestingInterop*' -o -iname '*ResultDataPublisher*' -o -iname '*XCUnit*' \) \
            -maxdepth 6 2>/dev/null | sed "s|$inner_mount|<image>|" | sort
          hdiutil detach "$inner_mount" >/dev/null 2>&1
        else
          echo "could not be attached"
        fi
      done
      find "$mount" \( -iname '*XCTest*' -o -iname '*XCUI*' -o -iname '*XCTAuto*' \) -maxdepth 6 2>/dev/null \
        | sed "s|$mount|<image>|" | sort
      found=1
      hdiutil detach "$mount" >/dev/null 2>&1
    else
      echo "could not be attached"
    fi
  done < <(find "$folder" -maxdepth 5 -name '*.dmg' 2>/dev/null)
done
[ "$found" -eq 1 ] || echo "no disk image found on this Mac (Xcode installs it with: xcodebuild -runFirstLaunch)"
endgroup

runner="$products/JarvisRunner-Runner.app"
group "the built runner"
if [ -d "$runner" ]; then
  find "$runner" -maxdepth 4 | sed "s|$products/||" | sort | head -n 120
  plutil -p "$runner/Info.plist"
  for test_bundle in "$runner"/PlugIns/*.xctest; do
    [ -f "$test_bundle/Info.plist" ] && plutil -p "$test_bundle/Info.plist"
  done
else
  echo "not built: $runner"
fi
endgroup

group "what the runner links against, and where it looks"
for binary in "$runner/JarvisRunner-Runner" "$runner"/PlugIns/*.xctest/JarvisRunner; do
  [ -f "$binary" ] || continue
  echo "-- ${binary#"$products"/}"
  lipo -archs "$binary"
  otool -L "$binary" | sed 1d
  otool -l "$binary" | awk '/LC_RPATH/ { want = 1 } want && $1 == "path" { print "rpath " $2; want = 0 }'
done
endgroup
exit 0
