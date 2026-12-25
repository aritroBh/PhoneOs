#!/usr/bin/env bash
# Puts Jarvis and its runner on your iPhone from a Mac, with a free Apple ID, and starts the
# runner. The guide that goes with it: docs/INSTALL.md.
#
#   scripts/install-on-iphone.sh [--team TEAM] [--bundle-id ID] [--device NAME] [--dry-run]
#   scripts/install-on-iphone.sh --refresh     sign again, for another 7 days
#   scripts/install-on-iphone.sh --start       only start the runner (after a restart of the iPhone)
#
#   --team TEAM      the ten-character id of the team that signs; needed once, and only when
#                    Xcode knows none or more than one
#   --bundle-id ID   the id Jarvis is installed under (default: one made from your team id)
#   --device NAME    which iPhone, by name or UDID, when more than one is connected
#   --through-xcode  start the runner as a test run by Xcode, in this window, until you press
#                    Control-C. The script does it by itself when the runner does not stay open.
#   --dry-run        print the commands and change nothing
#
# Team and id are remembered in Shell/Config/Local.xcconfig, which git ignores. When a step
# fails, the script says why and what to do; run the same command again afterwards and it goes
# on from there. Logs: Shell/build/iphone/logs.
#
# Written for bash 3.2 (the macOS system bash).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
shell="$(dirname "$here")"

# quoted WORD: the word as it can be pasted into a command. Not by printf %q: with the bash of
# macOS that tears characters such as Japanese ones apart.
quoted() {
  local word="$1"
  case "$word" in
    "" | *[!A-Za-z0-9_./:=,@%+-]*)
      word=$(printf '%s' "$word" | LC_ALL=C tr '\000-\037\177' '?' | LC_ALL=C sed "s/'/'\\\\''/g")
      word="'$word'"
      ;;
  esac
  printf '%s' "$word"
}

# typed PATH: the path as it can be typed in any Terminal window, whatever folder it is in.
typed() {
  # The ~ is for whoever reads it.
  # shellcheck disable=SC2088
  case "$1" in "$HOME"/*) printf '~/%s' "$(quoted "${1#"$HOME"/}")" ;; *) quoted "$1" ;; esac
}

me="$(typed "$here/install-on-iphone.sh")"
out="$shell/build/iphone"
logs="$out/logs"
derived="$out/DerivedData"
local_config="$shell/Config/Local.xcconfig"
app="$derived/Build/Products/Release-iphoneos/Jarvis.app"
runner="$derived/Build/Products/Release-iphoneos/JarvisRunner-Runner.app"

tab=$'\t'

team="" bundle_id="" wanted_device="" mode=install dry_run=0 through_xcode=0

# ---------------------------------------------------------------- talking to the owner
say() { printf '%s\n' "$*"; }
step() { printf '\n== %s\n' "$*"; }

# stop CAUSE NEXT [LOG]: every way this script ends early says what happened and what to do.
stop() {
  {
    printf '\nStopped: %s\n\nWhat to do: %s\n' "$1" "$2"
    if [ -n "${3:-}" ]; then printf 'Full log: %s\n' "$3"; fi
    printf 'Then run the same command again: it goes on from here.\n'
  } >&2
  exit 1
}

# blocked CAUSE NEXT [LOG]: something the owner has to do first. A dry run says it and goes on.
blocked() {
  if [ "$dry_run" -eq 0 ]; then stop "$@"; fi
  printf 'It would stop here: %s\n%s\n' "$1" "$2"
}

usage_error() { echo "install-on-iphone: $* (see --help)" >&2; exit 2; }

show() { # a command, as it could be typed
  local word
  printf '  $'
  for word in "$@"; do printf ' %s' "$(quoted "$word")"; done
  printf '\n'
}

read_mac() { python3 -I "$here/lib/iphone.py" "$@"; }

# quietly NAME COMMAND...: runs it with its output in a log (without names: the owner may be asked
# to send it). In a dry run it is only shown.
quietly() {
  local log="$logs/$1.log" rc=0
  shift
  if [ "$dry_run" -eq 1 ]; then show "$@"; return 0; fi
  "$@" 2>&1 | read_mac clean > "$log" || rc=$?
  return "$rc"
}

# ---------------------------------------------------------------- arguments
while [ "$#" -gt 0 ]; do
  case "$1" in
    --team) [ "$#" -ge 2 ] || usage_error "--team needs a team id"; team="$2"; shift 2 ;;
    --bundle-id) [ "$#" -ge 2 ] || usage_error "--bundle-id needs an id"; bundle_id="$2"; shift 2 ;;
    --device) [ "$#" -ge 2 ] || usage_error "--device needs a name"; wanted_device="$2"; shift 2 ;;
    --refresh) mode=refresh; shift ;;
    --start) mode=start; shift ;;
    --through-xcode) through_xcode=1; shift ;;
    --dry-run) dry_run=1; shift ;;
    -h|--help) awk 'NR > 1 { if (!/^#/) exit; sub(/^# ?/, ""); print }' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) usage_error "unknown argument: $1" ;;
  esac
done
if [ -n "$team" ] && ! [[ "$team" =~ ^[A-Z0-9]{10}$ ]]; then
  usage_error "a team id is ten capital letters and digits, not \"$team\""
fi
# What Apple accepts in a bundle id, with at least one full stop, so that it looks like one.
if [ -n "$bundle_id" ] && ! [[ "$bundle_id" =~ ^[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$ ]]; then
  usage_error "a bundle id is made of letters, digits and hyphens with full stops between them, not \"$bundle_id\""
fi

# ---------------------------------------------------------------- 1. this Mac
missing="" xcode_major=0
lacks() { missing="$missing
  - $1
      $2"; }

# rustup puts its programs there; a Terminal window opened before it does not look for them there.
export PATH="$PATH:$HOME/.cargo/bin"


# have TOOL: whether it is there, on this Mac or fetched before.
have() {
  local folder
  for folder in "$out"/tools/xcodegen-*/xcodegen/bin "$out"/tools/cmake-*/CMake.app/Contents/bin; do
    if [ -d "$folder" ]; then case ":$PATH:" in *":$folder:"*) ;; *) export PATH="$PATH:$folder" ;; esac; fi
  done
  command -v "$1" >/dev/null 2>&1
}

# get TOOL WHAT_IT_DOES COMMAND...: fetches a tool that is not there, into Shell/build/iphone/tools.
get() {
  local tool="$1" what="$2"
  shift 2
  if have "$tool"; then return 0; fi
  [ "$dry_run" -eq 1 ] || say "Getting $tool ..."
  quietly "get-$tool" "$@" || true
  [ "$dry_run" -eq 1 ] || have "$tool" \
    || stop "$tool, which $what, could not be fetched." \
            "Check the internet connection of the Mac. If it stays: install Homebrew from https://brew.sh, then run: brew install $tool" "$logs/get-$tool.log"
}

# What the build needs besides Xcode and Rust, and what can be had without asking the owner.
# xcodegen and CMake are releases of their makers, pinned by their checksums.
get_tools() {
  local rust
  rust="$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$shell/../core/rust-toolchain.toml")"
  if ! rustup target list --installed --toolchain "$rust" 2>/dev/null | grep -x aarch64-apple-ios >/dev/null; then
    [ "$dry_run" -eq 1 ] || say "Getting Rust $rust for the iPhone ..."
    quietly rust rustup toolchain install "$rust" --profile minimal --no-self-update --target aarch64-apple-ios \
      || explain "$logs/rust.log" "Rust's parts for the iPhone could not be installed."
  fi
  get xcodegen "makes the Xcode project" env RUNNER_TEMP="$out/tools" GITHUB_PATH= "$here/install-xcodegen.sh"
  get cmake "builds the engine of the model" "$here/install-cmake.sh" "$out/tools"
}

check_mac() {
  step "Checking this Mac"
  [ "$(uname -s)" = "Darwin" ] \
    || stop "this is not a Mac." "Run it on a Mac with Xcode, or install the .ipa files instead (docs/INSTALL.md, way B)."
  # One list with everything, so the owner does not meet the gaps one by one.
  local version sdk
  if ! version="$(xcodebuild -version 2>/dev/null)"; then
    lacks "Xcode (free, from the App Store; open it once after installing)" \
          "sudo xcode-select -s /Applications/Xcode.app/Contents/Developer"
  else
    xcode_major="$(printf '%s\n' "$version" | sed -n 's/^Xcode \([0-9]*\).*/\1/p' | head -n 1)"
    if [ "${xcode_major:-0}" -lt 26 ]; then
      lacks "Xcode 26 or newer (this is $(printf '%s\n' "$version" | head -n 1))" "update it in the App Store"
    else
      xcodebuild -checkFirstLaunchStatus >/dev/null 2>&1 \
        || lacks "Xcode's first start (licence and components)" "sudo xcodebuild -license accept && sudo xcodebuild -runFirstLaunch"
      sdk="$(xcrun --sdk iphoneos --show-sdk-version 2>/dev/null || true)"
      [ -n "$sdk" ] || lacks "Xcode's iOS platform" "xcodebuild -downloadPlatform iOS"
    fi
  fi
  if [ "$mode" != start ] && { ! command -v rustup >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; }; then
    lacks "Rust, the language of Jarvis's core (free)" "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y"
  fi
  if [ -n "$missing" ]; then
    blocked "this Mac is not ready. Missing:$missing" "Paste the commands in the list into the Terminal, from the top."
  else
    say "${version%%$'\n'*}: ready."
  fi
  # There is a python3 on every Mac, but without these tools it only offers to install them.
  python3 -I -c '' >/dev/null 2>&1 \
    || stop "Apple's command line tools are missing." "Run: xcode-select --install, and press Install in the window that opens."
  if [ "$mode" != start ]; then get_tools; fi
}

# ---------------------------------------------------------------- 2. the iPhone
udid="" device_name="your iPhone" device_os=""

developer_mode_steps="On the iPhone: Settings > Privacy & Security > Developer Mode (at the very end), switch it on, tap Restart. After the restart unlock the iPhone, confirm Enable and enter your passcode. Then Settings > Developer: switch on Enable UI Automation."

# The iPhone Jarvis was installed on from this Mac: its id and its name.
remembered_phone="$out/phone"

# Which iPhone: the one that --device names; else the one Jarvis was installed on before; else the
# one on the cable. One that is only on the same Wi-Fi may be somebody else's: it is never taken
# without being named.
find_iphone() {
  step "Looking for your iPhone"
  local list="$out/devices.json" state id name os mode_status link
  local ready="" ready_count=0 other="" names="" known="" known_name="" near=""
  if ! xcrun devicectl list devices --timeout 10 --json-output "$list" 2>&1 | read_mac clean > "$logs/devices.log"; then
    stop "Xcode could not list the connected devices." "Unplug the iPhone and connect it again. If it stays: restart the Mac." "$logs/devices.log"
  fi
  if [ -z "$wanted_device" ] && [ -f "$remembered_phone" ]; then IFS="$tab" read -r known known_name < "$remembered_phone" || true; fi
  while IFS="$tab" read -r state id name os mode_status link; do
    if [ -n "$wanted_device" ]; then
      if [ "$wanted_device" != "$name" ] && [ "$wanted_device" != "$id" ]; then names="$names
  \"$name\" ($id)"; continue; fi
    elif [ -n "$known" ]; then
      if [ "$known" != "$id" ]; then continue; fi
    elif [ "$link" = wifi ]; then
      if [ "$state" != away ]; then near="$near \"$name\""; fi
      continue
    fi
    if [ "$state" = ready ]; then
      ready_count=$((ready_count + 1))
      ready="$id$tab$name$tab$os$tab$mode_status"
      names="$names
  \"$name\" ($id)"
    elif [ "$state" = unpaired ] || [ -z "$other" ]; then
      other="$state$tab$id$tab$name"
    fi
  done < <(read_mac phones "$list")
  # The one on the cable that still has to be trusted goes before any other.
  if [ -z "$known$wanted_device" ]; then case "$other" in unpaired*) ready_count=0 ;; esac; fi

  if [ "$ready_count" -eq 0 ]; then
    if [ "$dry_run" -eq 1 ]; then
      say "No iPhone is connected; the commands below say IPHONE-UDID instead."
      udid=IPHONE-UDID
      return 0
    fi
    IFS="$tab" read -r state id name <<<"$other" || true
    local another="For another iPhone: $me --device \"NAME\"."
    if [ "$state" = unpaired ]; then
      if [ -z "$names" ]; then another=""; else another=" $another"; fi
      stop "the iPhone \"$name\" does not trust this Mac yet." \
           "Unlock it, tap Trust and enter your passcode.$another If it does not ask: xcrun devicectl manage pair --device $(quoted "$id")"
    elif [ -n "$known" ]; then
      stop "the iPhone Jarvis was installed on from this Mac, \"$known_name\", is not connected." "Connect it with a cable and unlock it. $another"
    elif [ "$state" = away ]; then
      stop "the iPhone \"$name\" is known to this Mac but not connected." "Connect it with a cable and unlock it."
    elif [ -n "$wanted_device" ]; then
      stop "no iPhone called \"$wanted_device\" is connected." "Connected:${names:- none}
Use one of these names, or connect the iPhone and unlock it."
    fi
    if [ -n "$near" ]; then near=" (On the same Wi-Fi:$near. Such a one is only used when you name it: --device \"NAME\")"; fi
    stop "no iPhone is connected with a cable." "Connect it to this Mac, unlock it, and tap Trust when it asks.$near"
  fi
  [ "$ready_count" -eq 1 ] || stop "more than one iPhone is connected:$names" "Say which one, by its name or by the id in brackets: $me --device \"NAME\""

  IFS="$tab" read -r udid device_name device_os mode_status <<<"$ready"
  say "$device_name, iOS $device_os"
  if [ "${device_os%%.*}" != "-" ] && [ "${device_os%%.*}" -lt 26 ]; then
    blocked "Jarvis needs iOS 26 or newer; this iPhone has $device_os." "Update it: Settings > General > Software Update."
  fi
  if [ "$xcode_major" -ge 26 ] && [ "${device_os%%.*}" != "-" ] && [ "${device_os%%.*}" -gt "$xcode_major" ]; then
    say "Note: this Xcode ($xcode_major) is older than the iPhone's iOS. If the runner does not start, install Xcode ${device_os%%.*}. (Xcode 27 needs a Mac with Apple silicon and macOS 26.6.)"
  fi
  if [ "$mode_status" = disabled ]; then
    blocked "Developer Mode is off on this iPhone, so it does not start apps you signed yourself." "$developer_mode_steps"
  fi
}

# ---------------------------------------------------------------- 3. who signs, and the id
# The owner's own settings may have been written with any editor.
readable_settings() {
  read_mac setting "$local_config" DEVELOPMENT_TEAM > /dev/null 2>&1 \
    || stop "the file with your settings, $(typed "$local_config"), cannot be read." "Save it again as UTF-8 text, or delete it: the script then makes a new one."
}

choose_signing() {
  step "Signing"
  local remembered_team remembered_id found count
  readable_settings
  remembered_team="$(read_mac setting "$local_config" DEVELOPMENT_TEAM)"
  remembered_id="$(read_mac setting "$local_config" JARVIS_BUNDLE_ID)"
  if [ -z "$team" ]; then team="$remembered_team"; fi
  if [ -z "$team" ]; then
    found="$(read_mac teams)"
    count="$(printf '%s' "$found" | grep -c . || true)"
    if [ "$count" -eq 1 ]; then
      team="${found%%"$tab"*}"
    elif [ "$count" -gt 1 ]; then
      stop "this Mac can sign for more than one team:
$(printf '%s\n' "$found" | sed 's/^/  /')" "Say which one: $me --team TEAM (the ten characters at the start of a line; a free Apple ID is the \"Personal Team\")"
    elif [ "$dry_run" -eq 1 ]; then
      say "No team is known on this Mac yet; the commands below say YOURTEAMID."
      team=YOURTEAMID
    else
      # The project, for the owner to choose the team in: Xcode then makes the certificate.
      quietly xcodegen xcodegen generate --spec "$shell/project.yml" || explain "$logs/xcodegen.log" "The Xcode project could not be made."
      quietly open open "$shell/Jarvis.xcodeproj" || true
      stop "Xcode has not signed anything on this Mac yet, so it is not known who signs." \
           "Xcode opens now with the project (if not: open $(typed "$shell/Jarvis.xcodeproj")).
            1. Xcode > Settings > Accounts: press + and add the Apple ID that signs (a free one is enough).
            2. Click Jarvis at the top of the list on the left, then Jarvis under Targets, then Signing & Capabilities, and pick your name under Team."
    fi
  fi
  if [ -z "$bundle_id" ]; then bundle_id="$remembered_id"; fi
  # A bundle id belongs to the first account that registers it. A team id is unique, so an id
  # made from it is free, and it names nobody.
  if [ -z "$bundle_id" ]; then
    bundle_id="dev.jarvis.$(printf '%s' "$team" | tr '[:upper:]' '[:lower:]')"
  fi
  if [ "$bundle_id" = "$(read_mac setting "$shell/Config/Jarvis.xcconfig" JARVIS_BUNDLE_ID)" ]; then
    stop "$bundle_id is the id in the source: anybody can use it, so the runner gives no app of that id a key." "Choose one of your own: $me --bundle-id dev.jarvis.SOMETHING-OF-YOUR-OWN"
  fi
  say "Team $team, installed as $bundle_id"
  if [ -n "$remembered_id" ] && [ "$remembered_id" != "$bundle_id" ]; then
    say "Until now it was installed as $remembered_id. Under a new id Jarvis is a new app with empty settings: delete the old one and its runner from the iPhone, a free Apple ID allows three apps."
  fi
  if [ "$dry_run" -eq 1 ]; then
    show python3 -I "$here/lib/iphone.py" config "$local_config" "$bundle_id" "$team"
  elif [ "$remembered_id" != "$bundle_id" ] || [ "$remembered_team" != "$team" ]; then
    read_mac config "$local_config" "$bundle_id" "$team"
  fi
}

runner_id() { printf '%s.runner.xctrunner' "$bundle_id"; }

locked_words='could not be, unlocked|device (is|was) locked|passcode protected|DeviceLocked'
poll=3
# How long a locked iPhone is waited for: the owner went away while the first build ran.
unlock_wait=1800

# on_iphone NAME WHAT COMMAND...: a step on the iPhone; what goes wrong is explained, except that
# a locked iPhone is waited for. An iPhone locks itself long before a first build is done.
on_iphone() {
  local name="$1" what="$2" waited=0
  shift 2
  until quietly "$name" "$@"; do
    if ! grep -qiE "$locked_words" "$logs/$name.log" || [ "$waited" -ge "$unlock_wait" ]; then explain "$logs/$name.log" "$what"; fi
    if [ "$waited" -eq 0 ]; then say "The iPhone is locked. Unlock it and leave it unlocked; this goes on by itself."; fi
    sleep "$poll"
    waited=$((waited + poll))
  done
}

# ---------------------------------------------------------------- failures this script knows
# explain LOG WHAT: finds the known cause in the log and stops with it; otherwise it stops with
# WHAT and the last errors of the log.
explain() {
  local log="$1" what="$2" errors text
  # A build log is long and says much that is not the cause: only its error lines count. What
  # devicectl says is short, and the reason is in the lines after its "ERROR:".
  if grep -q '^Command line invocation:' "$log" 2>/dev/null; then text="$(grep -iE 'error|errSec|failed' "$log" || true)"; else text="$(cat "$log")"; fi
  matches() { grep -qiE "$1" <<<"$text"; }
  if matches '0xe8008024|provisioning profile is banned'; then
    stop "Apple has blocked this Apple ID for signing apps (\"The provisioning profile is banned\"). Signing again does not help, on this Mac or with another tool." \
         "Use another Apple ID, best one made only for this: add it in Xcode > Settings > Accounts, then $me --team TEAM --bundle-id ID with its team and an id you have not used. Jarvis is then a new app with empty settings." "$log"
  elif matches '0xe8008018|identity used to sign the executable is no longer valid'; then
    stop "the certificate that signed Jarvis is no longer valid. Another tool or Mac that signs with the same Apple ID replaces it." \
         "Run $me --refresh, and sign with this Apple ID on this Mac only. If it stays: Apple may have blocked the Apple ID for signing; use another one." "$log"
  elif matches 'explicitly trusted by the user|invalid code signature, inadequate entitlements'; then
    stop "the iPhone does not trust your Apple ID as a developer yet." \
         "With the iPhone online: Settings > General > VPN & Device Management > your Apple ID under \"Developer App\" > Trust. If you did that already: tap Verify App there; if this stays, Apple may have blocked the Apple ID for signing (docs/INSTALL.md)." "$log"
  elif matches 'developer mode( is)? (disabled|not enabled|off)|enable developer mode'; then
    stop "Developer Mode is off on the iPhone." "$developer_mode_steps" "$log"
  elif matches 'Timed out while enabling automation mode|Not authorized for performing UI testing actions'; then
    stop "iOS did not allow the runner to see the screen and tap." \
         "Look at the iPhone while the runner starts, and enter the passcode within a minute when it asks. Settings > Developer > Enable UI Automation has to be on, and iPhone Mirroring closed on this Mac." "$log"
  elif matches "$locked_words"; then
    stop "the iPhone is locked." "Unlock it and leave it unlocked until the script is done." "$log"
  elif matches 'maximum number of (installed )?apps|free development profiles has been reached|maximum number of apps for free'; then
    stop "a free Apple ID allows three of your own apps on an iPhone, and they are used up." \
         "Delete one of them from the iPhone (Jarvis and its runner need two of the three)." "$log"
  elif matches 'maximum (number of )?App ID|App ID limit'; then
    stop "a free Apple ID can make ten new app ids in seven days, and they are used up." \
         "Use the id you had before ($me --bundle-id ID), or wait until the first of them is seven days old." "$log"
  elif matches 'cannot be registered to your development team|is not available\. Change your bundle identifier'; then
    stop "the id $bundle_id belongs to another Apple account." "Choose another one: $me --bundle-id dev.jarvis.SOMETHING-OF-YOUR-OWN" "$log"
  elif matches 'No Accounts?( for Team|: Add| with)|Unable to log in|session (has )?expired|Please sign in again|missing Xcode-Username'; then
    stop "Xcode is not signed in to the Apple ID of team $team." "Xcode > Settings > Accounts: add the Apple ID, or sign in again. For another team: $me --team TEAM" "$log"
  elif matches 'License Agreement'; then
    stop "Apple wants its new developer agreement accepted." "Sign in at https://developer.apple.com/account and accept it." "$log"
  elif matches 'disk image could not be mounted|DeveloperDiskImage|Personalization of the'; then
    stop "Xcode could not load its developer files onto the iPhone." \
         "Check that Mac and iPhone are online (Apple signs these files for your iPhone), then restart the iPhone. After an iOS update, update Xcode too." "$log"
  elif matches 'errSecInternalComponent|User interaction is not allowed'; then
    stop "macOS did not let Xcode use your signing key." "Run it in the Terminal app on the Mac itself, and choose Always Allow when macOS asks for your password." "$log"
  elif matches 'Please download and install the platform|is not installed\. .*Components'; then
    stop "Xcode has no iOS platform for this iPhone." "Run: xcodebuild -downloadPlatform iOS" "$log"
  elif matches 'not available because it is|Unable to find a (device|destination)|(specified )?device (was )?not (found|connected)|No such device'; then
    stop "the iPhone went away or is not ready yet." "Connect it with a cable, unlock it, and wait until Xcode > Window > Devices and Simulators shows it without a message." "$log"
  elif matches 'could not (connect|be reached|download)|network connection was lost|appears to be offline|timed out.*apple\.com'; then
    stop "Apple's servers could not be reached." "Check the internet connection of the Mac." "$log"
  fi
  errors="$(grep -E '(^|[[:space:]])(error|ERROR):' "$log" | sort -u | tail -n 12 || true)"
  [ -n "$errors" ] || errors="$(tail -n 12 "$log")"
  stop "$what
$errors" "This one is not in the script's list: send the log, and what $(typed "$here/device-facts.sh") prints." "$log"
}

# ---------------------------------------------------------------- 4. build
# What a finished build was made from: the sources, the signing and the iPhone. The same
# again means there is nothing to build, so a run after a failed later step gets there at once.
fingerprint() {
  # Without git it cannot be told what changed: never the same twice, so it always builds. The
  # same when git answers for a folder around this one, which does not hold these files.
  if ! git -C "$here" ls-files --error-unmatch install-on-iphone.sh >/dev/null 2>&1; then echo "no git: $(date) $$"; return 0; fi
  (
    cd "$shell/.."
    git rev-parse HEAD
    git diff HEAD --binary | shasum
    git ls-files --others --exclude-standard -z | xargs -0 shasum
    cat "$local_config" # git ignores it
    echo "$team $bundle_id $udid"
    xcodebuild -version
  ) 2>/dev/null | shasum | cut -d' ' -f1
}

# Whether the package's signature lasts for another day at least; less would hardly survive the
# installation.
lasts() {
  local ends
  ends="$(read_mac expiry "$1" 2>/dev/null)" || return 1
  [ "${ends%%.*}" -ge 1 ]
}

# The right to more memory than iOS gives an app by itself: room beside the model on the phone,
# which works without it. Not every Apple ID gets it, and Jarvis must not fail to install for that.
memory_right=com.apple.developer.kernel.increased-memory-limit
# What the app asks for on this Mac when the Apple ID was refused that right; empty: everything.
less=""

xcode_build() { # xcode_build NAME ARGS...
  local name="$1"
  shift
  [ "$dry_run" -eq 1 ] || say "Building $name ..."
  if quietly "$name" xcodebuild -project "$shell/Jarvis.xcodeproj" -destination "platform=iOS,id=$udid" \
    -derivedDataPath "$derived" -skipPackagePluginValidation -allowProvisioningUpdates \
    -allowProvisioningDeviceRegistration COMPILER_INDEX_STORE_ENABLE=NO ${less:+"JARVIS_ENTITLEMENTS=$less"} "$@"; then
    return 0
  fi
  if [ -z "$less" ] && grep -qE "error:.*(Increased Memory Limit|$memory_right)" "$logs/$name.log"; then
    say "Apple does not give this Apple ID the right to more memory. Jarvis goes without it: iOS then ends it at 3.4 GB instead of 6 GB. Its models fit into that too."
    less="$out/$team.entitlements"
    read_mac without "$shell/App/Jarvis/Jarvis.entitlements" "$memory_right" "$less"
    xcode_build "$name" "$@"
  else
    explain "$logs/$name.log" "Xcode could not build and sign $name."
  fi
}

# The iPhone has its own copy of Apple's test libraries. A runner that carries another one can
# only be started by Xcode, and Xcode 26 puts one in. Taking it out breaks the signature, so it is
# made again, by the same certificate and with the same rights.
strip_runner() {
  local certificates identity
  if [ "$dry_run" -eq 1 ]; then return 0; fi
  if [ -z "$(find "$runner/Frameworks" -mindepth 1 -maxdepth 1 2>/dev/null | head -n 1)" ]; then return 0; fi
  certificates="$(mktemp -d)"
  if quietly codesign codesign -d --extract-certificates="$certificates/c" "$runner" && [ -f "$certificates/c0" ]; then
    identity="$(shasum -a 1 "$certificates/c0" | cut -d' ' -f1 | tr '[:lower:]' '[:upper:]')"
  else
    identity=""
  fi
  rm -rf "$certificates"
  [ -n "$identity" ] || explain "$logs/codesign.log" "The runner's signature could not be read."
  rm -rf "$runner/Frameworks"
  quietly codesign codesign --force --sign "$identity" --preserve-metadata=identifier,entitlements,flags "$runner" \
    || explain "$logs/codesign.log" "The runner could not be signed again."
}

build() {
  step "Building and signing"
  local wanted=""
  if [ "$dry_run" -eq 0 ]; then
    wanted="$(fingerprint)"
    if [ "$mode" != refresh ] && [ "$(cat "$out/built" 2>/dev/null)" = "$wanted" ] && lasts "$app" && lasts "$runner"; then
      say "Nothing changed since the last build."
      return 0
    fi
    rm -f "$out/built"
    say "The first time this can take half an hour. If macOS asks for your password for \"codesign\", enter the one of this Mac and choose Always Allow. Logs: $logs"
  fi
  if [ "$mode" = refresh ]; then
    # Xcode keeps using the profile it has until that one runs out. With it out of the way it
    # asks Apple for a new one, good for another 7 days. Moved aside, not deleted.
    local old
    mkdir -p "$out/old-profiles"
    while IFS= read -r old; do
      [ -n "$old" ] || continue
      if [ "$dry_run" -eq 1 ]; then show mv "$old" "$out/old-profiles/"; else mv "$old" "$out/old-profiles/"; fi
    done < <(read_mac profiles "$bundle_id" "$(runner_id)" "$bundle_id.activity")
  fi
  # Refused in an earlier run: not asked for again.
  if [ -f "$out/$team.entitlements" ]; then less="$out/$team.entitlements"; fi
  [ "$dry_run" -eq 1 ] || say "Building the core ..."
  quietly bootstrap env JARVIS_DEVICE_ONLY=1 "$here/bootstrap.sh" || explain "$logs/bootstrap.log" "The Rust core could not be built."
  quietly xcodegen xcodegen generate --spec "$shell/project.yml" || explain "$logs/xcodegen.log" "The Xcode project could not be made."
  xcode_build Jarvis -scheme Jarvis -configuration Release build
  # Release as well: the runner reads whole screens for days, and the app in it is built already.
  xcode_build JarvisRunner -scheme JarvisRunner -configuration Release build-for-testing
  strip_runner
  if [ "$dry_run" -eq 0 ]; then printf '%s\n' "$wanted" > "$out/built"; fi
}

# ---------------------------------------------------------------- 5. install
install_apps() {
  step "Installing on $device_name"
  local name package
  for name in Jarvis JarvisRunner; do
    if [ "$name" = Jarvis ]; then package="$app"; else package="$runner"; fi
    on_iphone "install-$name" "$name could not be installed." xcrun devicectl device install app --device "$udid" "$package"
    if [ "$dry_run" -eq 0 ]; then say "$name is installed."; fi
  done
  if [ "$dry_run" -eq 0 ]; then printf '%s\t%s\n' "$udid" "$device_name" > "$remembered_phone"; fi
}

# ---------------------------------------------------------------- 6. start
# list_processes: reads what runs on the iPhone into `listed`; fails when it cannot be read.
listed=""
list_processes() {
  xcrun devicectl device info processes --device "$udid" --json-output "$out/processes.json" 2>&1 | read_mac clean > "$logs/processes.log" || return 1
  listed="$(read_mac processes "$out/processes.json")"
}

# pid PATH_END: the process in `listed` whose program ends with PATH_END; nothing when there is none.
pid() {
  local number path
  while IFS="$tab" read -r number path; do
    case "$path" in */"$1") echo "$number"; return 0 ;; esac
  done <<<"$listed"
}

# What Xcode prints before and after the test. During it, it prints every text the runner types and
# every address it opens; that is not kept.
around_the_test() {
  awk '/^Test Case .* started/ { during = 1; print "(What the runner did is left out here: it quotes the screen.)" }
       /^(Testing failed:|\*\* TEST)/ { during = 0 }
       !during { print; fflush() }'
}

# iOS lets a runner see the screen and tap when the owner has entered the passcode, at its start.
about_the_passcode() {
  if pgrep -f "iPhone Mirroring.app/Contents/MacOS/iPhone Mirroring" >/dev/null 2>&1; then
    say "iPhone Mirroring is open on this Mac. Quit it now (Command-Q): it takes the question for the passcode away from the iPhone."
  fi
  say "If the iPhone asks for your passcode, enter it within a minute: it allows the runner to see the screen and tap for Jarvis. (Settings > Developer > Enable UI Automation has to be on for that.)"
}

records=""
trap 'if [ -n "$records" ]; then rm -rf "$records"; fi' EXIT

start_through_xcode() {
  say "Starting the runner as a test run by Xcode. Leave this window open and the iPhone connected for as long as you use Jarvis. Control-C stops the runner."
  local command=(xcodebuild test-without-building -project "$shell/Jarvis.xcodeproj" -scheme JarvisRunner -configuration Release
    -destination "platform=iOS,id=$udid" -derivedDataPath "$derived")
  if [ "$dry_run" -eq 1 ]; then show "${command[@]}" -resultBundlePath SOMEWHERE-TEMPORARY/run.xcresult; return 0; fi
  [ -d "$runner" ] || stop "there is no build of the runner on this Mac." "Run $me without --start: it builds, installs and starts."
  finish
  about_the_passcode
  # The result of a test run holds the same texts, and the key Jarvis was started with. It goes
  # with its folder when this script ends, also by Control-C.
  records="$(mktemp -d)"
  "${command[@]}" -resultBundlePath "$records/run.xcresult" 2>&1 | around_the_test | read_mac clean > "$logs/through-xcode.log" \
    || explain "$logs/through-xcode.log" "The runner stopped."
}

# How long the runner may take to open Jarvis. The system gives a test runner 30 seconds to
# leave the front; the owner has to find and enter a passcode in the same time; Jarvis starts.
start_wait=120

start_runner() {
  step "Starting the runner"
  if [ "$through_xcode" -eq 1 ]; then start_through_xcode; return 0; fi
  if [ "$dry_run" -eq 1 ]; then
    show xcrun devicectl device process launch --device "$udid" --terminate-existing "$(runner_id)"
    say "It then waits until the runner has opened Jarvis. When the runner closes again instead:"
    start_through_xcode
    return 0
  fi
  local before="" now="" running="" seen=0 waited=0 alive=0 tries=0
  # The Jarvis that is open now, so that it is not taken for one the runner opens.
  until list_processes; do
    tries=$((tries + 1))
    if [ "$tries" -ge 5 ]; then before=unknown; break; fi
    sleep "$poll"
  done
  [ -n "$before" ] || before="$(pid Jarvis.app/Jarvis)"
  about_the_passcode
  on_iphone launch "The runner could not be started." xcrun devicectl device process launch --device "$udid" --terminate-existing "$(runner_id)"
  # The runner's first act is to open Jarvis, so a new Jarvis process shows that it works. A
  # Jarvis that was open already stays as it is; then a runner that is still there after
  # start_wait shows it: iOS ends one that does not get through its start much sooner.
  while [ "$waited" -lt "$start_wait" ]; do
    sleep "$poll"
    waited=$((waited + poll))
    list_processes || continue
    alive=0
    running="$(pid JarvisRunner-Runner.app/JarvisRunner-Runner)"
    now="$(pid Jarvis.app/Jarvis)"
    if [ "$before" = unknown ]; then before="$now"; fi
    if [ -n "$running" ]; then
      seen=1 alive=1
      if [ -n "$now" ] && [ "$now" != "$before" ]; then say "The runner is running and has opened Jarvis."; return 0; fi
    elif [ "$seen" -eq 1 ] || [ "$waited" -ge 15 ]; then
      say "The runner closed again before it could open Jarvis. iOS does that when the passcode is not entered in time, and some versions do it to every runner started this way."
      start_through_xcode
      return 0
    fi
  done
  if [ -n "$before" ] && [ "$alive" -eq 1 ]; then
    say "The runner is running. In Jarvis, Apps > Runner and model says whether the two have found each other."
    return 0
  fi
  stop "the runner is open on the iPhone but has not opened Jarvis." \
       "Look at the iPhone: enter the passcode if it asks; if the runner's screen is in front, swipe up to go to the Home Screen and wait half a minute. Is Settings > Developer > Enable UI Automation on, and iPhone Mirroring closed? If nothing changes: $me --start --through-xcode"
}

# ---------------------------------------------------------------- the end
finished=0
finish() {
  if [ "$dry_run" -eq 1 ]; then printf '\nNothing was changed: this was a dry run.\n'; return 0; fi
  [ "$finished" -eq 0 ] || return 0
  finished=1
  step "Jarvis is on $device_name"
  say "Jarvis leads you through the rest on the iPhone. Leave JarvisRunner-Runner open in the background; holding both volume buttons stops it at any time."
  local ends=""
  [ ! -d "$app" ] || ends="$(read_mac expiry "$app" 2>/dev/null || true)"
  if [ -n "$ends" ]; then
    say "Signed until ${ends#*"$tab"}. Before that: $me --refresh"
    if [ "$mode" = refresh ] && [ "${ends%%.*}" -lt 6 ]; then
      say "That is less than the 7 days a new signature has: Apple gave back the old one. Try again when it has run out."
    fi
  fi
  say "If the runner closes again at once one day (after an iOS update or a restart): connect the iPhone and run $me --start"
}

mkdir -p "$logs"
check_mac
if [ "$mode" = start ]; then
  find_iphone
  readable_settings
  bundle_id="${bundle_id:-$(read_mac setting "$local_config" JARVIS_BUNDLE_ID)}"
  if [ -z "$bundle_id" ]; then
    blocked "it is not known under which id Jarvis was installed from this Mac." "Run $me without --start first, or say the id: --bundle-id ID"
    bundle_id=YOUR.BUNDLE.ID
  fi
else
  find_iphone
  choose_signing
  build
  install_apps
fi
start_runner
finish
