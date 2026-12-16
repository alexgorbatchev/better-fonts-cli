---
name: better-fonts
description: Use when operating better-fonts to inspect, patch, or restore macOS application fonts and manage its settings.
author: alexgorbatchev
metadata:
  created_on: 2026-10-14 11:57
  last_modified: 2026-12-16 05:38
  status: current
---

Read [operations](references/operations.md) before changing an app bundle, [configuration](references/configuration.md) for config fields, built-in apps and environment variables, and [commands](references/commands.md) for flag semantics beyond `--help`.

Set `AGENT=1` for NDJSON app records. Start with `better-fonts status`, then preview one target before mutating it:

```sh
AGENT=1 better-fonts patch slack --font 'JetBrains Mono' --dry-run
AGENT=1 better-fonts patch slack --font 'JetBrains Mono' --no-restart
AGENT=1 better-fonts unpatch slack --no-restart
```

Exit codes: 0 success; 1 filesystem, native tool, configuration or release failure; 2 invalid arguments; 6 the bundle replacement was committed but restart or cleanup failed, so inspect the installed app before retrying; 130 cancelled.

## Contributing fixes

When you verify a bug in this tool or a mismatch between this skill and the tool, fix it in
<https://github.com/alexgorbatchev/better-fonts-cli> with a regression test that fails without the fix, and open a
pull request. Use a minimal sanitized reproduction; keep raw logs, transcripts, credentials, private
endpoints and caller data out of the pull request.
