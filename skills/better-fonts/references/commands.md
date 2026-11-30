---
created_on: 2026-10-14 11:57
last_modified: 2026-11-30 14:00
status: current
---

## Commands

- `better-fonts`: show help when no command is supplied.
- `better-fonts patch [apps]...`: patch selected applications. Targets accept IDs, case-insensitive names, registered paths, existing `.app` paths, `*`, or `all`. Omitted targets use configured apps (default all).
- `better-fonts unpatch [apps]...`: restore selected applications, using the same target selection. A clean app needs no mutation.
- `better-fonts status`: inspect every registered app: installed, patched, font.
- `better-fonts list`: list built-in and custom app definitions.
- `better-fonts config`: configuration command group; without a command it shows help.
- `better-fonts config path`: print the effective path without creating a file.
- `better-fonts config init`: create annotated defaults if absent, preserving existing configuration.
- `better-fonts config show`: create defaults if absent and print the file contents.
- `better-fonts upgrade`: replace the running executable with the latest GitHub release.
- `better-fonts completion <shell>`: print a native completion script. shell is bash, zsh, fish, or powershell; output is a script in both modes.
- `better-fonts skill`: print the Skills CLI installation command and canonical skill URL, with identical bytes in both modes. Accepts global options and no additional positional arguments or command-specific flags; performs no network or configuration access.
- `better-fonts help [COMMAND...]`: show help for the named command path. `--help` and `-h` show help on every command. Agent help starts with the skill alert.

## Global flags

| Flag | Type | Default | Contract |
| :--- | :--- | :--- | :--- |
| `--config`, `-c` | PathBuf | unset; resolved config path | TOML file path |
| `--verbose`, `-v` | bool | false | Print the restart setting of each changed app in human output |
| `--version` | bool | false | Root only: print the raw version and newline, without labels |
| `--help`, `-h` | bool | false | Print help without executing a mutation |

## Mutation flags

| Flag | Type | Default | Contract |
| :--- | :--- | :--- | :--- |
| `--font`, `-f` | String | unset; per-app then global font | patch only; name without NUL, empty means unset |
| `--driver` | enum value | unset; registered or autodetected | electron or native-hook, case-insensitive |
| `--restart` | bool | unset; per-app then global true | Optional value requires `=`; bare flag means true |
| `--no-restart` | bool | false | Set restart false; wins over --restart |
| `--no-backup` | bool | false | patch only; remove the native `.bak` copy after a successful patch, keeping `.orig` |
| `--dry-run` | bool | false | Inspect targets without compiling, signing, quitting, or replacing bundles |

Boolean flags accept a bare form or `=true`/`=false`.

Completion flag `--no-descriptions` has type bool, default false; it removes descriptions from generated scripts.

Read [configuration](configuration.md) for all environment variables and [operations](operations.md) for outputs and side effects.
