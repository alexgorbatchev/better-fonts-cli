---
created_on: 2026-10-14 11:57
last_modified: 2026-11-30 14:00
status: current
---

Resolve configuration as `$XDG_CONFIG_HOME/better-fonts/config.toml`, otherwise `~/.config/better-fonts/config.toml`. When that file is missing and XDG_CONFIG_HOME is unset, an existing `~/Library/Application Support/better-fonts/config.toml` from earlier macOS releases is used. Resolve build/process cache as `$XDG_CACHE_HOME/better-fonts`, otherwise `~/.cache/better-fonts`. Empty XDG variables select the fallback. `HOME` supplies the platform home resolution. CLI `--config` overrides the configuration path.

Set `AGENT=1`, `true`, or `yes` for app NDJSON records; unset, 0, or other values select human output. Human text folds home paths to `~`; JSON records and `config path` print real paths.

Global TOML fields:

- `font`: string, default `Maple Mono Normal NF`; empty font selects that default.
- `apps`: array of target strings, default `['*']`; an empty array selects all.
- `restart`: boolean, default true.
- `apps_config`: table keyed by app ID, each with `font` string and optional `restart` boolean. A blank per-app font inherits global.
- `custom_apps`: array of app tables, default empty.

Explicit `--font` and restart options override per-app settings, which override global settings. App selection accepts trimmed case-insensitive IDs/names and wildcards; configured names that match no app are ignored. Duplicate app paths execute once.

Custom app fields: `id` (required, without control characters or `*/`; a built-in app wins over a custom one with its ID), `name` (string), `path` (required bundle path), `driver` (electron default or native-hook, case-insensitive), `process_name` (application name for quit/open; empty skips restart commands), `asar_path` (default app.asar relative to Contents/Resources), and `preload_path` (required for Electron, packed archive path). `unpack_flags` is retained configuration data with no runtime effect because archive rewrites preserve unpacked entries directly.

Built-in IDs: paseo, signal, slack, rekordbox, engine-dj, telegram, chatgpt, amp, orca, claude. Locations default to Applications; ChatGPT, Amp, Orca and Claude also check the home Applications directory. Paseo, Signal, Slack, Orca and Claude use the Electron driver, the others the native hook. Rekordbox checks version 7, version 6, then the flat bundle location. Slack chooses its architecture-specific ASAR when present. Arbitrary Electron bundles use app.asar, or the only ASAR, and default preload.js; configure custom_apps for other layouts.

Native runtime `BETTER_FONTS_NAME` overrides the compiled hook font when valid UTF-8. `BETTER_FONTS_DEBUG=1` enables hook diagnostics on stderr.

`upgrade` installs from the GitHub Releases of alexgorbatchev/better-fonts-cli. To use another channel, configure all three nonempty values: `BETTER_FONTS_RUST_RELEASE_BASE_URL`, `BETTER_FONTS_RUST_RELEASE_OWNER`, `BETTER_FONTS_RUST_RELEASE_REPO`. The base URL uses HTTPS except loopback HTTP for explicit local testing. A partial channel is invalid. Archives are named `better-fonts_<version>_<os>_<arch>.tar.gz`; releases cover macOS on arm64 and amd64.
