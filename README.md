`better-fonts` applies a chosen font to macOS desktop applications. It supports Electron preload patches and native CoreText hooks, with per-app settings and recovery copies.

![Engine DJ with custom font](screenshots/engine-dj.png)

![Rekordbox with custom font](screenshots/rekordbox.png)

# What It Does

- **Choose fonts:** Apply a global font, a per-app override, or an explicit command option.
- **Inspect apps:** List supported applications and report installed patches.
- **Restore fonts:** Remove injected Electron code or restore a native executable.
- **Preserve bundles:** Prepare and sign a separate copy before replacing an app.

# Supported Applications

| Application | ID | Driver |
| :--- | :--- | :--- |
| Paseo | `paseo` | `electron` |
| Signal | `signal` | `electron` |
| Slack | `slack` | `electron` |
| Orca | `orca` | `electron` |
| Claude | `claude` | `electron` |
| ChatGPT | `chatgpt` | `native-hook` |
| Amp | `amp` | `native-hook` |
| Rekordbox | `rekordbox` | `native-hook` |
| Engine DJ | `engine-dj` | `native-hook` |
| Telegram | `telegram` | `native-hook` |

Other bundles can be patched by path or declared as custom apps.

# How It Works

- Inspect applications with `better-fonts status`.
- Select app IDs, app names, or an application bundle path when patching.
- Use `--dry-run` to inspect targets without compiling or changing bundles.
- Apply the selected font and optionally restart each application.

# How it Really Works

- Settings live in `$XDG_CONFIG_HOME/better-fonts/config.toml`, falling back to `~/.config/better-fonts/config.toml`. A file that an earlier release created in `~/Library/Application Support/better-fonts` stays in use until one exists there. Build artifacts and process captures use `$XDG_CACHE_HOME/better-fonts`, falling back to `~/.cache/better-fonts`.
- Electron patches edit the configured packed preload, neutralize Electron's built-in `autoUpdater` (`setFeedURL`, `checkForUpdates`, `quitAndInstall`) in the `package.json` `main` entrypoint when packed as UTF-8 JavaScript (preventing infinite ad-hoc signature update download loops while keeping `EventEmitter` methods and other exports intact), preserve other archive contents and metadata, disable embedded archive integrity validation, and ad-hoc sign the staged app. Unpatch removes both the font and auto-updater injections (including legacy preload-only bundles); the integrity fuse remains disabled.
- Native patches compile a font-specific CoreText hook and matching launcher. The hook also adds the font stylesheet to WKWebView content, which CoreText interposition cannot reach. The original executable is preserved as `.bak` and `.orig`; unpatch restores it and retains `.bak`. `better-fonts patch all --no-backup` patches every installed supported app and removes the extra `.bak` copies.
- Bundle replacement requires write permission beside the application and enough space for staged and original copies. A persistent adjacent lock coordinates writers. Compilation, signing, and quit failures leave the original bundle intact; publication failure attempts restoration.
- Restart failure after replacement exits 6 because the patch is already committed. Cancellation exits 130; invalid arguments exit 2; other failures exit 1. Success exits 0.
- Human mode prints readable lines; `AGENT=1`, `true`, or `yes` prints app results as newline-delimited JSON with real paths. Returned errors appear once on stderr. Human text folds home paths to `~`.

# Prerequisites

- macOS and an installed target application for bundle mutation.
- [Apple Command Line Tools](https://developer.apple.com/xcode/resources/) providing `clang` and `lipo` for native hooks, plus macOS `codesign`; restarting uses `osascript`, `pgrep`, and `open`.
- The requested font installed on the Mac.

# Installation

Download the macOS archive for your processor from [GitHub Releases](https://github.com/alexgorbatchev/better-fonts-cli/releases) and put the `better-fonts` executable on `PATH`. `better-fonts upgrade` installs later releases. Contributor build instructions are in [AGENTS.md](AGENTS.md). The last Go revision is on the `go-legacy` branch.

# Quick Start

```sh
better-fonts --version
better-fonts config init
better-fonts status
better-fonts patch slack --font 'JetBrains Mono' --dry-run
better-fonts patch slack --font 'JetBrains Mono' --no-restart
better-fonts unpatch slack --no-restart
```

Sample Output for `better-fonts status`:

```text
APP         DRIVER        INSTALLED   PATCHED   CURRENT FONT           PATH
---         ------        ---------   -------   ------------           ----
Slack       electron      Yes         Yes       Maple Mono Normal NF   /Applications/Slack.app
Telegram    native-hook   Yes         No        -                      /Applications/Telegram.app
```

# Options & Flags

| Flag | Short | Default | Description |
| :--- | :--- | :--- | :--- |
| `--config <path>` | `-c` | XDG config path above | Read this TOML file |
| `--verbose` | `-v` | `false` | Print the restart setting of each changed app |
| `--version` | | `false` | Print only the version and newline |
| `--help` | `-h` | | Show command help |

`better-fonts patch` and `better-fonts unpatch` accept app names, IDs, `.app` paths, or `all`:

| Flag | Short | Default | Description |
| :--- | :--- | :--- | :--- |
| `--font <name>` | `-f` | Per-app font, then global `Maple Mono Normal NF` | Patch only: override the font |
| `--driver <driver>` | | App registry or automatic detection | Choose `electron` or `native-hook` |
| `--restart[=true\|false]` | | Per-app setting, then global `true` | Explicitly override restart behavior |
| `--no-restart` | | `false` | Override restart behavior to false; wins over `--restart` |
| `--no-backup` | | `false` | Patch only: remove the extra executable backup after a successful patch |
| `--dry-run` | | `false` | Inspect without compilation or bundle mutation |

`better-fonts completion <shell>`:

| Flag | Short | Default | Description |
| :--- | :--- | :--- | :--- |
| `--no-descriptions` | | `false` | Omit descriptions from bash, zsh, fish, or powershell completion |

# Configuration

```toml
font = 'Maple Mono Normal NF'
apps = ['slack', 'telegram']
restart = false

[apps_config.slack]
font = 'JetBrains Mono'
restart = true
```

Explicit font and restart options take precedence over per-app and global settings. See the [operational skill](skills/better-fonts/SKILL.md) for custom app definitions, output fields, and all commands. The offline `skill` command prints how to install that skill.

# License

[MIT](LICENSE), Alex Gorbatchev.
