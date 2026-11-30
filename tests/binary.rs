use std::{
    fs,
    process::{Command, Output},
};

fn run(directory: &std::path::Path, arguments: &[&str], agent: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_better-fonts"))
        .env_clear()
        .envs(std::env::vars_os().filter(|(name, _)| name == "LLVM_PROFILE_FILE"))
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", directory)
        .env("XDG_CONFIG_HOME", directory.join("config"))
        .env("XDG_CACHE_HOME", directory.join("cache"))
        .env("AGENT", agent)
        .current_dir(directory)
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn binary_handles_raw_version_help_relative_configuration_and_errors_once() {
    let directory = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap();
    for mode in ["0", "1", "true", "yes"] {
        let output = run(directory.path(), &["--version"], mode);
        assert!(output.status.success());
        assert_eq!(output.stdout, b"1.6.0\n");
        assert!(output.stderr.is_empty());
        let output = run(directory.path(), &["--help"], mode);
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout)
                .unwrap()
                .starts_with("ALERT:"),
            mode != "0"
        );
    }
    assert!(!directory.path().join("config").exists());
    let output = run(directory.path(), &["config", "path"], "1");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "{}\n",
            directory
                .path()
                .join("config/better-fonts/config.toml")
                .display()
        )
    );
    let output = run(
        directory.path(),
        &["--config", "local.toml", "config", "init"],
        "0",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(directory.path().join("local.toml").is_file());
    let output = run(
        directory.path(),
        &["--config", "local.toml", "config", "show"],
        "1",
    );
    assert!(output.status.success());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Maple Mono")
    );
    fs::write(directory.path().join("local.toml"), "invalid=[").unwrap();
    let output = run(
        directory.path(),
        &["--config", "local.toml", "config", "show"],
        "1",
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr)
            .unwrap()
            .matches("ERR:")
            .count(),
        1
    );
    let output = run(directory.path(), &["patch", "--driver", "wrong"], "1");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

#[test]
fn xdg_fallback_remains_home_dot_config_instead_of_platform_application_support() {
    let directory = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_better-fonts"))
        .env_clear()
        .envs(std::env::vars_os().filter(|(name, _)| name == "LLVM_PROFILE_FILE"))
        .env("HOME", directory.path())
        .env("AGENT", "1")
        .args(["config", "path"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "{}\n",
            directory
                .path()
                .join(".config/better-fonts/config.toml")
                .display()
        )
    );
}

#[test]
fn skill_install_help_and_existing_completion_work() {
    let binary = env!("CARGO_BIN_EXE_better-fonts");
    let install = std::process::Command::new(binary)
        .env("AGENT", "0")
        .args(["skill", "install", "--help"])
        .output()
        .unwrap();
    assert!(
        install.status.success(),
        "{}",
        String::from_utf8_lossy(&install.stderr)
    );
    assert!(String::from_utf8(install.stdout).unwrap().contains("<dir>"));

    let parent = std::path::Path::new(binary).parent().unwrap();
    let collision = std::process::Command::new(binary)
        .env("AGENT", "0")
        .args(["skill", "install"])
        .arg(parent)
        .output()
        .unwrap();
    assert!(!collision.status.success());
    let diagnostics = [collision.stdout, collision.stderr].concat();
    assert!(
        String::from_utf8(diagnostics)
            .unwrap()
            .contains("skill destination already exists")
    );

    let completion = std::process::Command::new(binary)
        .env("AGENT", "0")
        .args(["completion", "bash"])
        .output()
        .unwrap();
    assert!(
        completion.status.success(),
        "{}",
        String::from_utf8_lossy(&completion.stderr)
    );
    assert!(
        String::from_utf8(completion.stdout)
            .unwrap()
            .contains("complete ")
    );
}

#[test]
fn upgrade_reports_a_current_version_from_the_configured_channel() {
    use std::io::{Read, Write};
    let directory = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let length = stream.read(&mut request).unwrap();
        stream
            .write_all(b"HTTP/1.1 302 Found\r\nLocation: /owner/repo/releases/tag/v1.6.0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
        String::from_utf8_lossy(&request[..length]).into_owned()
    });
    let output = Command::new(env!("CARGO_BIN_EXE_better-fonts"))
        .env_clear()
        .envs(std::env::vars_os().filter(|(name, _)| name == "LLVM_PROFILE_FILE"))
        .env("HOME", directory.path())
        .env("BETTER_FONTS_RUST_RELEASE_BASE_URL", base)
        .env("BETTER_FONTS_RUST_RELEASE_OWNER", "owner")
        .env("BETTER_FONTS_RUST_RELEASE_REPO", "repo")
        .arg("upgrade")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "Checking for latest release...\nbetter-fonts is already up to date (v1.6.0).\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        server
            .join()
            .unwrap()
            .contains("/owner/repo/releases/latest")
    );
}
