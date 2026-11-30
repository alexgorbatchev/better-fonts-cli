use super::{Environment, human, record};
use crate::{
    Error, Result,
    app::{self, App, Apply, Driver},
    config::Config,
    invalid,
    process::Runner,
};
use cli_command_kit::Mode;
use serde_json::json;
use std::{io::Write, path::Path};
use tokio_util::sync::CancellationToken;

pub(super) fn registry(config: &Config, environment: &Environment) -> Result<Vec<App>> {
    app::registry(
        config,
        Path::new("/Applications"),
        environment.home.as_deref(),
    )
}

pub(super) fn list(apps: &[App], environment: &Environment, output: &mut impl Write) -> Result<()> {
    if environment.mode == Mode::Agent {
        for app in apps {
            record(
                output,
                &json!({"app":app.name,"id":app.id,"driver":app.driver,"path":app.path}),
            )?;
        }
        return Ok(());
    }
    let rows = apps.iter().map(|app| {
        [
            app.id.clone(),
            app.name.clone(),
            app.driver.to_string(),
            app.path.display().to_string(),
        ]
    });
    table(
        ["ID", "NAME", "DRIVER", "DEFAULT PATH"],
        rows,
        environment,
        output,
    )
}

pub(super) fn status(
    apps: &[App],
    environment: &Environment,
    output: &mut impl Write,
) -> Result<()> {
    let mut rows = Vec::new();
    for app in apps {
        let status = app.status();
        if environment.mode == Mode::Agent {
            record(
                output,
                &match &status {
                    Ok(s) => {
                        json!({"app":app.name,"id":app.id,"driver":app.driver,"path":app.path,"installed":s.installed,"patched":s.patched,"font":s.font})
                    }
                    Err(e) => {
                        json!({"app":app.name,"id":app.id,"driver":app.driver,"path":app.path,"installed":true,"error":e.to_string()})
                    }
                },
            )?;
            continue;
        }
        let yes = |value| if value { "Yes" } else { "No" }.to_owned();
        let (installed, patched, font) = match status {
            Ok(s) => (
                yes(s.installed),
                yes(s.patched),
                match (s.patched, s.font) {
                    (false, _) => "-".into(),
                    (true, font) => font.unwrap_or_else(|| "unknown".into()),
                },
            ),
            Err(e) => (yes(true), format!("Error: {e}"), "-".into()),
        };
        rows.push([
            app.name.clone(),
            app.driver.to_string(),
            installed,
            patched,
            font,
            app.path.display().to_string(),
        ]);
    }
    if environment.mode == Mode::Agent {
        return Ok(());
    }
    table(
        [
            "APP",
            "DRIVER",
            "INSTALLED",
            "PATCHED",
            "CURRENT FONT",
            "PATH",
        ],
        rows.into_iter(),
        environment,
        output,
    )
}

/// Left-aligned columns three spaces apart, with an underline below each header.
fn table<const N: usize>(
    headers: [&str; N],
    rows: impl Iterator<Item = [String; N]>,
    environment: &Environment,
    output: &mut impl Write,
) -> Result<()> {
    let mut lines = vec![
        headers.map(str::to_owned),
        headers.map(|h| "-".repeat(h.chars().count())),
    ];
    lines.extend(rows.map(|row| row.map(|cell| environment.display(&cell))));
    let widths: Vec<usize> = (0..N)
        .map(|column| {
            lines
                .iter()
                .map(|line| line[column].chars().count())
                .max()
                .unwrap_or_default()
        })
        .collect();
    for line in lines {
        for (cell, width) in line[..N - 1].iter().zip(&widths) {
            write!(output, "{cell:width$}   ")?;
        }
        writeln!(output, "{}", line[N - 1])?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn mutate(
    operation: &str,
    leaf: &clap::ArgMatches,
    config: &Config,
    environment: &Environment,
    runner: &dyn Runner,
    output: &mut impl Write,
    token: &CancellationToken,
    verbose: bool,
) -> Result<()> {
    let patch = operation == "patch";
    let queries: Vec<String> = leaf
        .get_many::<String>("apps")
        .map(|values| values.cloned().collect())
        .unwrap_or_default();
    let targets = app::select(
        &registry(config, environment)?,
        &queries,
        config,
        leaf.get_one::<Driver>("driver").copied(),
    )?;
    if targets.is_empty() {
        writeln!(output, "No matching applications found to {operation}.")?;
        return Ok(());
    }
    let font = leaf
        .try_get_one::<String>("font")
        .ok()
        .flatten()
        .map(String::as_str)
        .filter(|font| !font.trim().is_empty());
    let restart = if leaf.get_flag("no-restart") {
        Some(false)
    } else {
        leaf.get_one::<bool>("restart").copied()
    };
    let mut failures = Vec::new();
    let mut committed = false;
    for app in targets {
        let options = Apply {
            font: config.font_for(&app.id, font),
            patch,
            restart: config.restart_for(&app.id, restart),
            dry_run: leaf.get_flag("dry-run"),
            no_backup: leaf
                .try_get_one::<bool>("no-backup")
                .ok()
                .flatten()
                .copied()
                .unwrap_or_default(),
            cache: &environment.cache,
        };
        match one(&app, &options, environment, runner, output, token, verbose) {
            Ok(()) => {}
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => {
                committed |= matches!(e, Error::Committed(_));
                failures.push(format!("{}: {e}", app.name));
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else if committed {
        Err(Error::Committed(failures.join("; ")))
    } else {
        Err(invalid(failures.join("; ")))
    }
}

fn one(
    app: &App,
    options: &Apply<'_>,
    environment: &Environment,
    runner: &dyn Runner,
    output: &mut impl Write,
    token: &CancellationToken,
    verbose: bool,
) -> Result<()> {
    let agent = environment.mode == Mode::Agent;
    let (name, path) = (&app.name, app.path.display());
    if !app.path.exists() {
        return if agent {
            record(
                output,
                &json!({"app":name,"state":"not-installed","path":app.path}),
            )
        } else {
            human(
                output,
                environment,
                &format!("{name} ({path}) is not installed."),
            )
        };
    }
    let state = match (options.dry_run, options.patch) {
        (true, _) => "dry-run",
        (false, true) => "patched",
        (false, false) => "unpatched",
    };
    if !agent {
        let verb = match (options.dry_run, options.patch) {
            (false, true) => "Patching",
            (false, false) => "Unpatching",
            (true, true) => "Would patch",
            (true, false) => "Would unpatch",
        };
        if !options.patch && !app.status()?.patched {
            return human(
                output,
                environment,
                &format!("{name} ({path}) is already in its clean unpatched state."),
            );
        }
        let mut line = format!("{verb} {name} [{}] ({path})", app.driver);
        if options.patch {
            line.push_str(&format!(" with font {:?}", options.font));
            if app.driver == Driver::NativeHook {
                line.push_str(" (Native CoreText hook)");
            }
        }
        human(output, environment, &format!("{line}..."))?;
        if verbose {
            human(
                output,
                environment,
                &format!("Restart: {}", options.restart),
            )?;
        }
    }
    app.apply(options, runner, token)?;
    if agent {
        record(
            output,
            &json!({"app":name,"state":state,"path":app.path,"font":options.font,"restart":options.restart}),
        )
    } else if options.dry_run {
        Ok(())
    } else {
        human(
            output,
            environment,
            &format!("Successfully {state} {name}!"),
        )
    }
}
