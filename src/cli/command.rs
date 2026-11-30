use crate::app::Driver;
use clap::{Arg, ArgAction, Command, builder::BoolishValueParser};
use cli_command_kit::{HelpOptions, Mode, TreeOptions};
use std::path::PathBuf;
pub fn help_options() -> HelpOptions {
    HelpOptions {
        disable_completion: true,
        skill: Some(
            cli_command_kit::SkillSource::new("alexgorbatchev/better-fonts-cli", "main")
                .expect("the fixed skill source names a GitHub repository"),
        ),
        tree: TreeOptions {
            hide_generated_commands: true,
            ..Default::default()
        },
        ..Default::default()
    }
}
/// A boolean flag that also accepts `=true` and `=false`.
fn boolean(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .action(ArgAction::Set)
        .num_args(0..=1)
        .require_equals(true)
        .default_missing_value("true")
        .value_parser(BoolishValueParser::new())
        .help(help)
}
fn switch(name: &'static str, help: &'static str) -> Arg {
    boolean(name, help).default_value("false")
}
fn mutation(
    name: &'static str,
    about: &'static str,
    long_about: &'static str,
    target: &'static str,
) -> Command {
    Command::new(name)
        .about(about)
        .long_about(long_about)
        .arg(
            Arg::new("apps")
                .value_name("apps")
                .num_args(0..)
                .help(target),
        )
        .arg(
            Arg::new("driver")
                .long("driver")
                .ignore_case(true)
                .value_parser(clap::value_parser!(Driver))
                .help("Override driver instead of automatic selection"),
        )
        .arg(boolean(
            "restart",
            "Restart application afterwards, overriding the configured setting",
        ))
        .arg(switch(
            "no-restart",
            "Do not restart application afterwards; wins over --restart",
        ))
        .arg(switch(
            "dry-run",
            "Report what would change without modifying application files",
        ))
}
pub fn command(mode: Mode) -> Command {
    let root = Command::new("better-fonts")
        .about("Patch and unpatch macOS Electron and Native applications with custom fonts")
        .long_about("better-fonts is a modular CLI tool for patching and unpatching macOS applications (Electron apps like Paseo, Signal, Slack, Orca, Claude, and Native apps like ChatGPT, Amp, Rekordbox, Engine DJ, Telegram, or any arbitrary .app bundle) with custom fonts.")
        .disable_version_flag(true)
        .arg(
            Arg::new("version")
                .long("version")
                .action(ArgAction::SetTrue)
                .help("Print the raw version string"),
        )
        .arg(
            Arg::new("config")
                .long("config")
                .short('c')
                .global(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("Path to config.toml"),
        )
        .arg(
            switch("verbose", "Print the restart setting of each changed application")
                .short('v')
                .global(true),
        )
        .subcommand(
            Command::new("config")
                .about("Manage better-fonts configuration")
                .subcommand(
                    Command::new("init")
                        .about("Create a default configuration file if not already present"),
                )
                .subcommand(Command::new("path").about("Print the path to config.toml"))
                .subcommand(
                    Command::new("show").about("Display the current configuration file contents"),
                ),
        )
        .subcommand(Command::new("list").about("List all supported applications"))
        .subcommand(
            mutation(
                "patch",
                "Patch applications to use the configured font",
                "Modifies applications to use your chosen font by patching preload scripts in Electron apps or injecting CoreText dynamic libraries in native apps.",
                "App names, IDs, or .app paths. Use all for every supported app. Omit for configured apps.",
            )
            .arg(
                Arg::new("font")
                    .long("font")
                    .short('f')
                    .value_parser(font_value)
                    .help("Override font name"),
            )
            .arg(switch(
                "no-backup",
                "Discard backup copies after a successful patch",
            )),
        )
        .subcommand(Command::new("status").about(
            "Show installation and patch status of supported applications",
        ))
        .subcommand(mutation(
            "unpatch",
            "Remove font patch from applications",
            "Restores original preload scripts or executables for applications, reverting them to their unpatched state.",
            "App names, IDs, or .app paths. Use all for every supported app. Omit for configured apps.",
        ))
        .subcommand(
            Command::new("upgrade")
                .about("Check for and install the latest release of better-fonts"),
        )
        .subcommand(
            Command::new("completion")
                .about("Print a completion script for the selected shell")
                .arg(Arg::new("shell").required(true).value_parser([
                    "bash",
                    "zsh",
                    "fish",
                    "powershell",
                ]))
                .arg(switch("no-descriptions", "Omit completion descriptions")),
        );
    cli_command_kit::setup(root, mode, &help_options()).expect("fixed command tree is valid")
}
fn font_value(value: &str) -> std::result::Result<String, String> {
    if value.contains('\0') {
        Err("font must contain no NUL".into())
    } else {
        Ok(value.into())
    }
}
