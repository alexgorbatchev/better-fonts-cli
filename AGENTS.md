---
created_on: 2026-10-14 11:57
last_modified: 2026-11-30 14:00
status: current
---

# better-fonts

The final Go implementation is on the `go-legacy` branch.

## Commands

- Prepare development dependencies: `just setup`.
- Build: `just build` writes `bin/better-fonts`.
- Run: `just run status`; agent mode: `just run-ai status`.
- Format: `just fmt`; strict lint: `just lint`; tests: `just test`.
- Full verification: `just check` includes at least 90% line coverage.
- CI (`.github/workflows/ci.yml`) runs `just check` on Linux and compiles the native assets on macOS. Pushing a `v*` tag builds and publishes macOS archives named `better-fonts_<version>_darwin_<arch>.tar.gz` plus `checksums.txt`; `better-fonts upgrade` downloads them by these names.

## Contracts

- Consult applicable skills before edits. Update `skills/better-fonts/SKILL.md` and its references in the same change as command, argument, option, default, environment, output, or side-effect changes. Verify with the native command tree and update document metadata.
- For executable behavior changes, add or update meaningful behavioral tests and apply the coverage scope and metrics in the `programming` skill. Record red/green and genuinely disabled implementation failures followed by exact restoration.
- Scope formatting to this package: `cargo fmt --package better-fonts-cli`. Shared dependencies outside this repository are pinned GitHub revisions.
- Preserve all unknown ASAR JSON metadata, unpacked entries, links, empty directories, untouched file integrity, executable flags, permissions, and extended attributes. Recalculate the edited file's existing SHA256 integrity using its recorded block size.
- Validate every Electron fuse occurrence before modifying any occurrence. Preserve universal binaries; integrity fuse v1 index 4 remains disabled on unpatch, matching the actual persisted archive operation.
- Keep compiled native assets architecture matched to the application. The Objective-C CoreText hook and C Mach-O launcher require Apple SDK tooling and actual macOS acceptance checks. Linux orchestration tests do not establish CoreText or Gatekeeper acceptance.
- Preserve CFBundleExecutable XML/binary plist behavior, `.bak` recovery, `.orig` launch targets, existing DYLD insertion libraries, private/system/icon font exclusions, and descriptor attributes.
- Stage a complete adjacent bundle, preserve symlinks and extended attributes, compile and sign before publication, and restore the original on publication failure. Keep the adjacent app lock inode persistent so concurrent cache settings share one lock.
- Propagate cancellation through native process groups. Report restart failures after publication with the committed error class and exit 6.
- Keep raw version output and skill-pointer bytes stable; print returned errors once in main. Route human-facing paths through shared home folding. Keep absolute/native paths for filesystem and process operations.
- Keep configurations, installed patches and command lines of the Go releases working: their config location, markers (`fonted-<id>-patch`, with the lowercase bundle name for unregistered apps), native hooks without a manifest, and flag forms.
- Print real paths in JSON records and `config path`. Give created files the permissions of ordinary new files.
- Keep the crate compiling on Windows and Linux; only macOS archives are released.
- Keep binaries, temporary files, and evidence ignored. Preserve MIT attribution.

## Verification boundaries

Use synthetic archives and isolated app bundles under project `.tmp/`, with real filesystem locks and subprocess cancellation tests. Tests inject Apple tool invocations without modifying installed apps. A real macOS patch requires separate verification of rendering, architecture, launch, signing, restart, and unpatch behavior.
