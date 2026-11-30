---
created_on: 2026-10-14 11:57
last_modified: 2026-11-30 14:00
status: current
---

## Bundle mutation

Use macOS with the selected font installed and writable target bundle parent. Native hooks need Apple clang/lipo and CoreText/Foundation/WebKit SDKs. They also add the font stylesheet to WKWebView content. Both drivers use codesign for ad-hoc signing; restart invokes osascript to quit, then open -a after replacement.

Electron edits the configured packed preload, preserving other file bytes, unknown archive metadata, unpacked entries, links, empty directories, executable flags, permissions, and extended attributes. It recalculates the edited file's existing SHA256 integrity. Font CSS excludes icon elements and preserves Anthropic icon fonts. Existing persisted Go injection blocks are recognized for removal/replacement. Unpatch retains disabled Electron embedded-ASAR validation.

Native hooks select CFBundleExecutable from XML/binary plist or require one unambiguous executable. They preserve original executable .bak and .orig files, compile architecture-matched hook/launcher artifacts, and store the configured font beside them. The launcher executes .orig and preserves other DYLD inserted libraries. Native unpatch restores .bak, falling back to .orig, removes hook/launcher metadata, and retains .bak. `--no-backup` removes .bak after patching; .orig stays, because the launcher runs it and unpatch restores it. Native patches from earlier releases have no metadata: the font is reported when it belongs to the Maple Mono family, otherwise as null.

Compilation cache keys include font, architectures, and hook/launcher sources. Complete cached artifacts avoid compilation. App bundle replacements hold a persistent adjacent lock, copy the whole bundle into an adjacent stage, sign before quitting, and publish by renaming. A bundle that another program replaced meanwhile is left alone. An app that was quit is started again even when publication failed. Failure before publication preserves the original. Publication failure attempts restoration; a failed restoration reports the retained original's path. Restart or backup cleanup failure after replacement returns exit 6. Separate app selections may already be committed when another app fails.

Dry-run resolves and inspects app status, with no compilation or bundle mutation; it may initialize absent configuration. Missing registered apps produce not-installed records; unknown explicit app selections fail. Cancellation kills in-flight subprocess groups and stops subsequent work. A cancellation after replacement can still accompany a committed error.

## Outputs

Agent list records contain `app`, `id`, `driver`, `path`. Status adds `installed`, `patched`, `font` (string or null), or `error` instead of `patched` and `font` when the app cannot be inspected; status still exits 0. Successful mutation records contain `app`, `state` (patched/unpatched/dry-run), `path`, `font`, `restart`. Missing installed targets emit `app`, `state` (not-installed), `path`. Records are newline-delimited JSON on stdout; their paths are real paths.

Human status and list print a table; mutations print one line before and one after each app. Config path prints the path, init what it did, and show the file contents. Version prints its raw value; completion prints a shell script; skill prints the exact offline pointer. Failures return through main once on stderr. Runtime errors have ERR prefix; parse errors use native parser diagnostics. upgrade prints whether a version was installed.

Use exit 0 for success, 1 for filesystem/native tool/configuration/release failures, 2 for invalid command arguments, 6 for an already committed mutation with subsequent failure, and 130 for cancellation.

CoreText rendering and macOS launch/signature acceptance are runtime verification boundaries; Linux fixture tests cover archive and orchestration behavior.
