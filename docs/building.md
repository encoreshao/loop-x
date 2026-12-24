# Building and running loopx and LoopX.app

Needs the Rust toolchain (`~/.cargo/bin` on `PATH`) and the Xcode Command Line
Tools. Full Xcode is not required.

## Build the backend

```bash
cargo build --release          # target/release/loopx
```

## Run Web mode

Use a throwaway sandbox so nothing touches the real `~/.loopx`:

```bash
export LOOP_ENGINEERING_HOME=$(mktemp -d)
export HOME=$(mktemp -d)
export LOOP_UPDATE_DIR=$(mktemp -d)
target/release/loopx serve --port 18420
```

Open `http://127.0.0.1:18420`. Without the three variables it uses the real
config and the default port 8420 (an install may have picked another port; see
the dashboard LaunchAgent plist).

## Build and run the Mac app

```bash
bin/scripts/build_loopx_app.sh target/release/loopx --arch arm64 --out dist/LoopX.app
open dist/LoopX.app
```

- `--install [DIR]` also copies the app to `/Applications` (or DIR) after quitting a running LoopX,
  so Launchpad and Spotlight find it; it does not open it.
- `--arch universal` needs a universal `loopx` (`lipo -create` the two cargo targets).
- The app icon comes from `assets/brand/AppIcon.iconset`. After replacing an image master in
  `assets/brand/`, rerun `bin/scripts/render_brand_assets.sh` (needs ImageMagick) and commit the
  rendered iconset, favicons and `crates/server/assets/brand/` images.
- "Check for Updates…" (the LoopX menu, the menu bar icon and Settings → About) installs the newest
  GitHub release over the app, local builds included. To build without an updater set both
  `SPARKLE_FEED_URL` and `SPARKLE_PUBLIC_ED_KEY` to `""`; a fork sets both to its own feed (https) and
  base64 Ed25519 public key. Setting only one is an error. See [RELEASING.md](RELEASING.md).
- Without `--sign IDENTITY` (or `LOOPX_SIGN_IDENTITY`) the app is ad-hoc signed, so the first
  launch may need right-click > Open, and LoopX's Keychain items stay readable by any program
  running as you. Sign with an identity from `security find-identity -v -p codesigning`
  (an `Apple Development: ...` certificate is enough on your own Mac) to lock them to LoopX.
  Keep signing with the same certificate: a build signed with another one, or an unsigned one,
  gets a Keychain prompt per item.
- The app is a regular app: a Dock icon, its own menu bar, and the dashboard window on launch. The
  menu bar icon and the notch or HUD stay as shortcuts once the backend is up.
- If launchd refuses to run the ad-hoc signed bundled agent (a crash report with
  `Launch Constraint Violation` in `~/Library/Logs/DiagnosticReports`), the app falls back
  to spawning the bundled `loopx serve` itself after a few seconds; that backend stops with
  the app and logs to `outputs/loopx-serve.log`. Developer ID signing removes the need for it.
- On launch the app registers the bundled `loopx` as a login-item agent with
  `SMAppService`, which changes the real machine. Use Web mode for sandboxed
  checks. If a `loopx serve` is already running (`loopx.lock`), the app connects
  to it and offers to replace it when it is older than the bundled one.

## Scheduled loops

`loopx serve` only serves the dashboard. Loops run when `loopx scheduler` polls. The
Mac app can do that for you: Settings > "Run scheduled automations while LoopX is open"
(off by default, since a due loop acts on the real GitLab and Slack) polls on launch and
every minute. Loops therefore only run while the app is open (turn on "Launch LoopX at
login" to cover that). Use one scheduler at a time: if you also load the `com.hermes.loop-engineering` launchd
agent (Web mode, `install-loopx.sh`), leave this setting off — the app no longer checks for it.

## Swift package only

```bash
cd macos/LoopX
swift build && swift test
swift run LoopX      # no bundled backend: start `loopx serve` separately
```

## Verify

```bash
cargo test && cargo clippy -- -D warnings && cargo fmt --check
```
