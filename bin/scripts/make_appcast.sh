#!/usr/bin/env bash
set -euo pipefail

# Writes the Sparkle appcast for one release and checks that an installed app would accept it:
#
#   bin/scripts/make_appcast.sh <LoopX.app> <LoopX-X.Y.Z.dmg> <notes.html|notes.txt> <download-url-prefix> <out.xml>
#
# The private key comes from $SPARKLE_KEY (CI), else from the login Keychain. Sparkle 2.6.4 ignores
# Markdown release notes. The tools are the ones SwiftPM fetched with the app (build the app first),
# or SPARKLE_BIN.

[ $# -eq 5 ] || { sed -n '4,6p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2; exit 2; }
APP="$1"; DMG="$2"; NOTES="$3"; PREFIX="${4%/}/"; OUT="$5"
LOOP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN="${SPARKLE_BIN:-$LOOP_DIR/macos/LoopX/.build/artifacts/sparkle/Sparkle/bin}"
[ -x "$BIN/generate_appcast" ] || { echo "error: no generate_appcast in $BIN (build the app first)" >&2; exit 1; }
case "$NOTES" in *.html|*.txt) ;; *) echo "error: release notes must be .html or .txt" >&2; exit 2 ;; esac

plist() { /usr/libexec/PlistBuddy -c "Print :$1" "$APP/Contents/Info.plist" 2>/dev/null; }
PUBLIC_KEY="$(plist SUPublicEDKey)" || { echo "error: $APP has no SUPublicEDKey, so it could never update again" >&2; exit 1; }
plist SUFeedURL >/dev/null || { echo "error: $APP has no SUFeedURL" >&2; exit 1; }
BUILD="$(plist CFBundleVersion)"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
name="$(basename "$DMG" .dmg)"
mkdir "$work/src"
cp "$DMG" "$work/src/$name.dmg"
cp "$NOTES" "$work/src/$name.${NOTES##*.}"

args=(--download-url-prefix "$PREFIX" --embed-release-notes -o "$work/appcast.xml" "$work/src")
if [ -n "${SPARKLE_KEY:-}" ]; then
  printf '%s' "$SPARKLE_KEY" | "$BIN/generate_appcast" --ed-key-file - "${args[@]}"
else
  "$BIN/generate_appcast" "${args[@]}"
fi

# A feed signed with another key than the app's is refused by every installed copy: check with the
# app's own public key before anything is published.
cat > "$work/verify.swift" <<'SWIFT'
import CryptoKit
import Foundation
let a = CommandLine.arguments
func fail(_ m: String) -> Never { FileHandle.standardError.write(Data("error: \(m)\n".utf8)); exit(1) }
guard let doc = try? XMLDocument(contentsOf: URL(fileURLWithPath: a[1])),
      let item = try? doc.nodes(forXPath: "//item").first as? XMLElement,
      let enc = item.elements(forName: "enclosure").first else { fail("the appcast has no update") }
let version = item.elements(forName: "sparkle:version").first?.stringValue
guard version == a[4] else { fail("the appcast offers build \(version ?? "none"), the app is \(a[4])") }
guard enc.attribute(forName: "url")?.stringValue == a[5] else { fail("wrong download URL") }
guard item.elements(forName: "description").first?.stringValue?.isEmpty == false else { fail("no release notes") }
guard let sig = enc.attribute(forName: "sparkle:edSignature")?.stringValue.flatMap({ Data(base64Encoded: $0) }),
      let key = Data(base64Encoded: a[3]).flatMap({ try? Curve25519.Signing.PublicKey(rawRepresentation: $0) }),
      let dmg = try? Data(contentsOf: URL(fileURLWithPath: a[2])), key.isValidSignature(sig, for: dmg)
else { fail("the update is not signed with the key the app trusts (SPARKLE_ED_PRIVATE_KEY does not match SUPublicEDKey)") }
SWIFT
swift "$work/verify.swift" "$work/appcast.xml" "$DMG" "$PUBLIC_KEY" "$BUILD" "$PREFIX$name.dmg"

cp "$work/appcast.xml" "$OUT"
echo "==> appcast for build $BUILD: $OUT (signature matches the app's key)"
