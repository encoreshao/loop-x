#!/usr/bin/env bash
set -euo pipefail

# Builds the native LoopX.app (macos/LoopX, Swift) as a universal bundle:
#
#   bin/scripts/build_loopx_app.sh <path-to-loopx-binary> [--out dist/LoopX.app] [--arch universal|arm64|x86_64] [--sign IDENTITY] [--install [DIR]]
#
# The bundle embeds <path-to-loopx-binary> as Contents/Helpers/loopx plus a LaunchAgent plist under
# Contents/Library/LaunchAgents, which the app registers with SMAppService so the backend outlives
# the app. --sign (default: $LOOPX_SIGN_IDENTITY) signs with a codesigning identity from
# `security find-identity -v -p codesigning`, e.g. "Apple Development: ..." or "Developer ID
# Application: ..."; without one the bundle is ad-hoc signed. Only an Apple-issued identity keeps
# LoopX's Keychain items locked to LoopX across rebuilds (keychain::locked_to_this_app).
# Notarization is not done here.
# Nothing here registers a login item or touches ~/Library/LaunchAgents: the app does that itself,
# on the machine that runs it.
#
# --install copies the finished bundle to DIR (default /Applications), after quitting a running
# LoopX and its backend, so the app is found by Launchpad and Spotlight. It does not launch it.
#
# Sparkle: the app embeds Sparkle.framework and starts the updater only when both SPARKLE_FEED_URL
# (https) and SPARKLE_PUBLIC_ED_KEY (base64 Ed25519 public key, `generate_keys`) are set in the
# environment; they become SUFeedURL / SUPublicEDKey in Info.plist. Unset, the app has no updater.
#
# Needs only the Command Line Tools (no Xcode). For a universal app, pass a universal `loopx`
# (lipo -create the two cargo targets); an arm64-only one still builds but only runs on Apple silicon.

LOOP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PKG="$LOOP_DIR/macos/LoopX"
OUT="$LOOP_DIR/dist/LoopX.app"
ARCH="universal"
INSTALL_DIR=""
LOOPX_BIN=""
SIGN_IDENTITY="${LOOPX_SIGN_IDENTITY:--}"
BUNDLE_ID="com.hermes.loopx"
AGENT_LABEL="com.hermes.loopx.backend"
AWAKE_LABEL="com.hermes.loopx.awake"

usage() { sed -n '4,6p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit "${1:-2}"; }

while [ $# -gt 0 ]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --arch) ARCH="$2"; shift 2 ;;
    --sign) SIGN_IDENTITY="$2"; shift 2 ;;
    --install)
      if [ $# -gt 1 ] && [ "${2#-}" = "$2" ] && [ -d "$2" ]; then INSTALL_DIR="$2"; shift 2; else INSTALL_DIR="/Applications"; shift; fi ;;
    -h|--help) usage 0 ;;
    -*) echo "unknown option: $1" >&2; usage ;;
    *) [ -z "$LOOPX_BIN" ] && LOOPX_BIN="$1" || { echo "unexpected argument: $1" >&2; usage; }; shift ;;
  esac
done

[ -n "$LOOPX_BIN" ] || { echo "error: path to the loopx binary is required" >&2; usage; }
[ -x "$LOOPX_BIN" ] || { echo "error: $LOOPX_BIN is not an executable file" >&2; exit 1; }
case "$ARCH" in
  universal) ARCH_FLAGS=(--arch arm64 --arch x86_64) ;;
  arm64|x86_64) ARCH_FLAGS=(--arch "$ARCH") ;;
  *) echo "error: --arch must be universal, arm64 or x86_64" >&2; exit 2 ;;
esac

# `loopx --version` prints "loopx X.Y.Z"; the app compares this with the running backend's version.
VERSION="$("$LOOPX_BIN" --version | awk '{print $NF}')"
if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
  echo "error: could not read a version from '$LOOPX_BIN --version' (got '$VERSION')" >&2; exit 1
fi
# CFBundleShortVersionString allows only MAJOR.MINOR.PATCH, so a pre-release drops its suffix.
# CFBundleVersion appends a build number (LOOPX_BUILD_NUMBER; CI passes its run number) so every
# distributed build sorts strictly higher than the last one, which Sparkle relies on.
SHORT_VERSION="${VERSION%%-*}"
BUILD_NUMBER="${LOOPX_BUILD_NUMBER:-$(git -C "$LOOP_DIR" rev-list --count HEAD 2>/dev/null || echo 0)}"
case "$BUILD_NUMBER" in ''|*[!0-9]*) echo "error: LOOPX_BUILD_NUMBER must be a non-negative integer (got '$BUILD_NUMBER')" >&2; exit 2 ;; esac
BUNDLE_VERSION="$SHORT_VERSION.$BUILD_NUMBER"

echo "==> building LoopX (release, $ARCH)"
swift build -c release --package-path "$PKG" "${ARCH_FLAGS[@]}" --product LoopX
BIN_DIR="$(swift build -c release --package-path "$PKG" "${ARCH_FLAGS[@]}" --show-bin-path)"
APP_BIN="$BIN_DIR/LoopX"
SPARKLE_FW="$BIN_DIR/Sparkle.framework"
[ -d "$SPARKLE_FW" ] || SPARKLE_FW="$(find "$BIN_DIR" -maxdepth 2 -name Sparkle.framework -type d | head -n1)"
[ -d "$SPARKLE_FW" ] || { echo "error: Sparkle.framework not found next to the build output" >&2; exit 1; }
[ -x "$APP_BIN" ] || { echo "error: build did not produce $APP_BIN" >&2; exit 1; }

echo "==> assembling $OUT"
case "$OUT" in /|""|"$HOME"|"$HOME/") echo "error: refusing to use '$OUT' as output" >&2; exit 2 ;; esac
rm -rf "$OUT"
mkdir -p "$OUT/Contents/Frameworks" "$OUT/Contents/MacOS" "$OUT/Contents/Helpers" "$OUT/Contents/Library/LaunchAgents" "$OUT/Contents/Resources"
cp "$APP_BIN" "$OUT/Contents/MacOS/LoopX"
ditto "$SPARKLE_FW" "$OUT/Contents/Frameworks/Sparkle.framework"
cp "$LOOPX_BIN" "$OUT/Contents/Helpers/loopx"
chmod 755 "$OUT/Contents/MacOS/LoopX" "$OUT/Contents/Helpers/loopx"

# App icon: assets/brand/AppIcon.iconset (every size pre-rendered by render_brand_assets.sh)
# -> AppIcon.icns via iconutil. Falls back to downscaling assets/app-icon.png (1024px) with sips.
# Both tools ship with macOS.
ICON_SET_SRC="$LOOP_DIR/assets/brand/AppIcon.iconset"
ICON_SRC="$LOOP_DIR/assets/app-icon.png"
ICON_KEY=""
if [ -d "$ICON_SET_SRC" ]; then
  iconutil -c icns "$ICON_SET_SRC" -o "$OUT/Contents/Resources/AppIcon.icns"
  ICON_KEY="  <key>CFBundleIconFile</key><string>AppIcon</string>"
elif [ -f "$ICON_SRC" ]; then
  ICONSET="$(mktemp -d)/AppIcon.iconset"
  mkdir -p "$ICONSET"
  for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$ICON_SRC" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    sips -z "$((size * 2))" "$((size * 2))" "$ICON_SRC" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
  done
  iconutil -c icns "$ICONSET" -o "$OUT/Contents/Resources/AppIcon.icns"
  rm -rf "$(dirname "$ICONSET")"
  ICON_KEY="  <key>CFBundleIconFile</key><string>AppIcon</string>"
fi

# The start screen's logo and name images (LogoSVG.swift reads them from Resources).
BRAND_START="$LOOP_DIR/assets/brand/start"
[ -f "$BRAND_START/mark.png" ] && cp "$BRAND_START/mark.png" "$OUT/Contents/Resources/brand-mark.png"
[ -f "$BRAND_START/mark-light.png" ] && cp "$BRAND_START/mark-light.png" "$OUT/Contents/Resources/brand-mark-light.png"
[ -f "$BRAND_START/name.png" ] && cp "$BRAND_START/name.png" "$OUT/Contents/Resources/brand-name.png"
[ -f "$BRAND_START/name-light.png" ] && cp "$BRAND_START/name-light.png" "$OUT/Contents/Resources/brand-name-light.png"

SPARKLE_KEYS=""
if [ -n "${SPARKLE_FEED_URL:-}" ] && [ -n "${SPARKLE_PUBLIC_ED_KEY:-}" ]; then
  case "$SPARKLE_FEED_URL" in https://*) ;; *) echo "error: SPARKLE_FEED_URL must be https" >&2; exit 2 ;; esac
  SPARKLE_KEYS="  <key>SUFeedURL</key><string>$SPARKLE_FEED_URL</string>
  <key>SUPublicEDKey</key><string>$SPARKLE_PUBLIC_ED_KEY</string>
  <key>SUEnableAutomaticChecks</key><true/>"
elif [ -n "${SPARKLE_FEED_URL:-}${SPARKLE_PUBLIC_ED_KEY:-}" ]; then
  echo "error: set both SPARKLE_FEED_URL and SPARKLE_PUBLIC_ED_KEY, or neither" >&2; exit 2
fi

cat > "$OUT/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>LoopX</string>
  <key>CFBundleDisplayName</key><string>LoopX</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleExecutable</key><string>LoopX</string>
$ICON_KEY
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$SHORT_VERSION</string>
  <key>CFBundleVersion</key><string>$BUNDLE_VERSION</string>
  <key>LoopXBundledVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>CFBundleURLTypes</key>
  <array><dict>
    <key>CFBundleURLName</key><string>$BUNDLE_ID</string>
    <key>CFBundleURLSchemes</key><array><string>loopx</string></array>
  </dict></array>
  <key>NSMicrophoneUsageDescription</key><string>LoopX turns what you say into chat messages.</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
$SPARKLE_KEYS
</dict>
</plist>
PLIST

# SMAppService.agent(plistName:) looks for exactly this file name under Contents/Library/LaunchAgents.
# KeepAlive.Crashed only: a clean "another backend already owns loopx.lock" exit must not respawn-loop.
cat > "$OUT/Contents/Library/LaunchAgents/$AGENT_LABEL.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$AGENT_LABEL</string>
  <key>BundleProgram</key><string>Contents/Helpers/loopx</string>
  <key>ProgramArguments</key>
  <array>
    <string>Contents/Helpers/loopx</string>
    <string>serve</string>
  </array>
  <key>AssociatedBundleIdentifiers</key>
  <array><string>$BUNDLE_ID</string></array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>Crashed</key><true/></dict>
  <key>ProcessType</key><string>Background</string>
</dict>
</plist>
PLIST

# Registered only when the user turns on "Stay awake on power" in Settings. caffeinate -s holds a
# PreventSystemSleep assertion, which macOS honors on AC power only, lid closed included.
cat > "$OUT/Contents/Library/LaunchAgents/$AWAKE_LABEL.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$AWAKE_LABEL</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/bin/caffeinate</string>
    <string>-s</string>
  </array>
  <key>AssociatedBundleIdentifiers</key>
  <array><string>$BUNDLE_ID</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ProcessType</key><string>Background</string>
</dict>
</plist>
PLIST

plutil -lint "$OUT/Contents/Info.plist" "$OUT/Contents/Library/LaunchAgents/$AGENT_LABEL.plist" \
  "$OUT/Contents/Library/LaunchAgents/$AWAKE_LABEL.plist" >/dev/null

if [ "$SIGN_IDENTITY" = "-" ]; then
  echo "==> ad-hoc signing (LoopX's Keychain items stay readable by /usr/bin/security)"
else
  echo "==> signing as $SIGN_IDENTITY"
fi
codesign --force --deep --timestamp=none -s "$SIGN_IDENTITY" "$OUT"
codesign --verify --deep --strict "$OUT"

if [ -n "$INSTALL_DIR" ]; then
  [ -d "$INSTALL_DIR" ] || { echo "error: install dir $INSTALL_DIR does not exist" >&2; exit 1; }
  TARGET="$INSTALL_DIR/LoopX.app"
  echo "==> installing to $TARGET"
  pkill -x LoopX 2>/dev/null || true
  pkill -f "$TARGET/Contents/Helpers/loopx serve" 2>/dev/null || true
  rm -rf "$TARGET"
  ditto "$OUT" "$TARGET"
  codesign --verify --deep --strict "$TARGET"
  echo "    installed: $TARGET (open it from Launchpad, Spotlight, or: open \"$TARGET\")"
fi

# Keep build output out of git without touching the repo's own .gitignore.
case "$OUT" in "$LOOP_DIR/dist/"*) printf '*\n' > "$LOOP_DIR/dist/.gitignore" ;; esac

echo "==> done: $OUT (loopx $VERSION, build $BUNDLE_VERSION)"
echo "    app:   $(lipo -archs "$OUT/Contents/MacOS/LoopX")"
echo "    loopx: $(lipo -archs "$OUT/Contents/Helpers/loopx")"
if [ "$ARCH" = universal ] && [ "$(lipo -archs "$OUT/Contents/Helpers/loopx" | wc -w | tr -d ' ')" -lt 2 ]; then
  echo "    note: the embedded loopx is not universal, so the bundle only runs on $(lipo -archs "$OUT/Contents/Helpers/loopx")"
fi
