---
created_on: 2026-10-14 11:57
last_modified: 2026-12-18 11:40
status: current
---

## Bundle mutation

Requires macOS, the selected font installed, and a writable bundle parent. Native hooks also need Apple clang/lipo and the CoreText/Foundation/WebKit SDKs. Both drivers ad-hoc sign with codesign; restart quits the app with osascript, polls `pgrep -x` until the process exits (up to 10s), replaces the bundle, and reopens it with `open -a`.

Electron rewrites the configured packed preload inside the ASAR and, when `package.json` resolves to a packed UTF-8 JavaScript `main` entrypoint, prepends a guarded shim (`fonted-<id>-autoupdate-patch`) that neutralizes Electron's built-in `autoUpdater` (`setFeedURL`, `checkForUpdates`, `quitAndInstall`) for both CommonJS and ESM entrypoints so ad-hoc signed apps do not repeatedly download rejected updates; everything else stays intact. Unpatch removes both injections (including preload blocks written by the Go releases and legacy preload-only bundles) and leaves embedded-ASAR validation disabled.

Native hooks keep `.bak` and `.orig` copies of the original executable; the launcher runs `.orig`. Unpatch restores `.bak`, falling back to `.orig`, and keeps `.bak`. `--no-backup` removes `.bak` after patching but keeps `.orig`. Native patches from older releases carry no metadata, so status reports their font only when it is in the Maple Mono family, otherwise null.

Each replacement copies the whole bundle to an adjacent stage under a persistent adjacent lock, signs it before quitting the app, and publishes by rename. A bundle that another program replaced meanwhile is left alone. A quit app is started again even when publication fails. Failure before publication leaves the original; a failed publication attempts restoration and reports the retained original's path if that fails too. Restart or backup-cleanup failure after replacement returns exit 6. With several apps selected, earlier apps may already be committed when a later one fails.

Dry-run inspects without compiling or mutating bundles, but may create an absent configuration file. Missing registered apps produce not-installed records; unknown explicit targets fail. Cancellation kills in-flight subprocess groups; one arriving after replacement can still accompany a committed error.

## Outputs

`AGENT=1` writes newline-delimited JSON on stdout with real paths. List records: `app`, `id`, `driver`, `path`. Status adds `installed`, `patched`, `font` (string or null), or `error` in place of `patched` and `font` when an app cannot be inspected; status still exits 0. Mutation records: `app`, `state` (patched, unpatched or dry-run), `path`, `font`, `restart`. Missing targets: `app`, `state` (not-installed), `path`.

Human output prints tables for status and list and one line before and after each mutated app, folding home paths to `~`. Errors go to stderr once; runtime errors start with `ERR`.
