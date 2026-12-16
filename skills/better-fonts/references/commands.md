---
created_on: 2026-10-14 11:57
last_modified: 2026-12-16 05:38
status: current
---

Commands: `better-fonts patch [apps]...` and `better-fonts unpatch [apps]...` take app IDs, case-insensitive names, registered paths, existing `.app` paths, `*` or `all`; omitted targets use the configured apps (default all). `better-fonts status`, `better-fonts list`, `better-fonts config` (`better-fonts config path` prints the path without creating a file, `better-fonts config init` creates annotated defaults if absent, `better-fonts config show` creates defaults if absent and prints them), `better-fonts upgrade` (replaces the running executable from GitHub Releases), `better-fonts completion <shell>` (bash, zsh, fish or powershell), `better-fonts help`, `better-fonts skill` (prints the offline install pointer) and `better-fonts skill install <dir>` (Git-installs the skill into `<dir>/better-fonts`, refusing an existing one, and prints `installed: <path>`).

Flags:

- `--config`, `-c`: path, default unset (resolved config path).
- `--verbose`, `-v`: bool, default false; print each changed app's restart setting in human output.
- `--version`: bool, default false; root only, prints the raw version.
- `--help`, `-h`: bool, default false.
- `--font`, `-f`: string, default unset (per-app, then global font); patch only.
- `--driver`: value, default unset (registered or autodetected); electron or native-hook.
- `--restart`: bool, default unset (per-app, then global true); a value needs `=`, as in `--restart=false`.
- `--no-restart`: bool, default false; wins over `--restart`.
- `--no-backup`: bool, default false; patch only, removes the native `.bak` after success and keeps `.orig`.
- `--dry-run`: bool, default false; inspects targets without compiling, signing, quitting or replacing bundles.
- `--no-descriptions`: bool, default false; completion only.
