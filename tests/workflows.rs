use better_fonts_cli::{
    Error, Result,
    app::{App, Apply, Driver},
    archive::Archive,
    cli::{self, Environment},
    process::Runner,
};
use cli_command_kit::Mode;
use serde_json::json;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tokio_util::sync::CancellationToken;
fn temp() -> tempfile::TempDir {
    tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap()
}
struct Tools {
    failure: Option<&'static str>,
    remove_stage: bool,
    calls: Mutex<Vec<String>>,
}
impl Runner for Tools {
    fn output(&self, program: &OsStr, args: &[OsString], _: &CancellationToken) -> Result<Vec<u8>> {
        let program = program.to_str().unwrap();
        self.calls.lock().unwrap().push(program.into());
        if self.failure == Some(program) {
            return Err(Error::Process {
                program: program.into(),
                message: "injected native-tool failure".into(),
            });
        }
        if program == "codesign" && self.remove_stage {
            fs::remove_dir_all(args.last().unwrap()).unwrap();
        }
        Ok(Vec::new())
    }
}
fn electron(root: &Path) -> App {
    let path = root.join("Demo.app");
    fs::create_dir_all(path.join("Contents/Resources")).unwrap();
    fs::create_dir_all(path.join("Contents/Frameworks/Electron Framework.framework/Versions/A"))
        .unwrap();
    let header = json!({"files":{"preload.js":{"size":6,"offset":"0"},"other":{"size":4,"offset":"6"},"empty":{"files":{}}}});
    let bytes = serde_json::to_vec(&header).unwrap();
    let padded = (bytes.len() + 3) & !3;
    let mut file = fs::File::create(path.join("Contents/Resources/app.asar")).unwrap();
    for word in [4, padded as u32 + 8, padded as u32 + 4, bytes.len() as u32] {
        file.write_all(&word.to_le_bytes()).unwrap();
    }
    file.write_all(&bytes).unwrap();
    file.write_all(&vec![0; padded - bytes.len()]).unwrap();
    file.write_all(b"code\n\nDATA").unwrap();
    let mut wire = better_fonts_cli::fuses::SENTINEL.to_vec();
    wire.extend([1, 5, b'0', b'0', b'0', b'0', b'1']);
    fs::write(
        path.join("Contents/Frameworks/Electron Framework.framework/Versions/A/Electron Framework"),
        wire,
    )
    .unwrap();
    App {
        id: "demo".into(),
        name: "Demo".into(),
        path,
        process_name: "Demo".into(),
        driver: Driver::Electron,
        asar_path: "app.asar".into(),
        preload_path: "preload.js".into(),
    }
}
#[test]
fn electron_patch_repatch_and_unpatch_preserve_preload_bytes_metadata_and_other_files() {
    let dir = temp();
    let app = electron(dir.path());
    let tools = Tools {
        failure: None,
        remove_stage: false,
        calls: Default::default(),
    };
    let token = CancellationToken::new();
    let cache = dir.path().join("cache");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("app.asar", app.path.join("Contents/Resources/alias")).unwrap();
    }
    let archive_path = app.path.join("Contents/Resources/app.asar");
    #[cfg(target_os = "linux")]
    xattr::set(&archive_path, "user.better-fonts-test", b"preserve").unwrap();
    app.apply(
        &Apply {
            font: "First Font",
            patch: true,
            restart: false,
            dry_run: false,
            no_backup: false,
            cache: &cache,
        },
        &tools,
        &token,
    )
    .unwrap();
    assert_eq!(app.status().unwrap().font.as_deref(), Some("First Font"));
    app.apply(
        &Apply {
            font: "Second Font",
            patch: true,
            restart: false,
            dry_run: false,
            no_backup: false,
            cache: &cache,
        },
        &tools,
        &token,
    )
    .unwrap();
    assert_eq!(app.status().unwrap().font.as_deref(), Some("Second Font"));
    app.apply(
        &Apply {
            font: "unused",
            patch: false,
            restart: false,
            dry_run: false,
            no_backup: false,
            cache: &cache,
        },
        &tools,
        &token,
    )
    .unwrap();
    assert!(!app.status().unwrap().patched);
    let mut archive = Archive::open(&archive_path).unwrap();
    assert_eq!(archive.extract("preload.js").unwrap(), b"code\n\n");
    assert_eq!(archive.extract("other").unwrap(), b"DATA");
    #[cfg(unix)]
    assert_eq!(
        fs::read_link(app.path.join("Contents/Resources/alias")).unwrap(),
        PathBuf::from("app.asar")
    );
    #[cfg(target_os = "linux")]
    assert_eq!(
        xattr::get(&archive_path, "user.better-fonts-test").unwrap(),
        Some(b"preserve".to_vec())
    );
}
#[test]
fn publication_failure_restores_original_and_quit_failure_prevents_publication() {
    for (failure, remove_stage) in [(None, true), (Some("osascript"), false)] {
        let dir = temp();
        let app = electron(dir.path());
        let original = fs::read(app.path.join("Contents/Resources/app.asar")).unwrap();
        let tools = Tools {
            failure,
            remove_stage,
            calls: Default::default(),
        };
        assert!(
            app.apply(
                &Apply {
                    font: "Font",
                    patch: true,
                    restart: true,
                    dry_run: false,
                    no_backup: false,
                    cache: &dir.path().join("cache")
                },
                &tools,
                &CancellationToken::new()
            )
            .is_err()
        );
        assert_eq!(
            fs::read(app.path.join("Contents/Resources/app.asar")).unwrap(),
            original
        );
        // An application that was quit is started again.
        assert_eq!(
            tools.calls.lock().unwrap().iter().any(|v| v == "open"),
            remove_stage
        );
    }
}
#[test]
fn restart_failure_is_committed_and_archive_paths_cannot_escape_staging() {
    let dir = temp();
    let mut app = electron(dir.path());
    let tools = Tools {
        failure: Some("open"),
        remove_stage: false,
        calls: Default::default(),
    };
    let error = app
        .apply(
            &Apply {
                font: "Font",
                patch: true,
                restart: true,
                dry_run: false,
                no_backup: false,
                cache: &dir.path().join("cache"),
            },
            &tools,
            &CancellationToken::new(),
        )
        .unwrap_err();
    assert!(matches!(error, Error::Committed(_)));
    assert!(app.status().unwrap().patched);
    app.asar_path = "../outside.asar".into();
    assert!(app.status().is_err());
    app.asar_path = dir.path().join("outside.asar");
    assert!(app.status().is_err());
}
#[tokio::test]
async fn cli_mutations_respect_config_overrides_and_return_batch_failures_once() {
    let dir = temp();
    let app = electron(dir.path());
    let environment = Environment {
        mode: Mode::Agent,
        home: Some(dir.path().into()),
        config: dir.path().join("config.toml"),
        cache: dir.path().join("cache"),
        release: BTreeMap::new(),
    };
    fs::write(&environment.config,format!("font='Global'\napps=['demo']\nrestart=false\n[apps_config.demo]\nfont='Per App'\n[[custom_apps]]\nid='demo'\nname='Demo'\npath={}\nprocess_name='Demo'\npreload_path='preload.js'\n",serde_json::to_string(&app.path).unwrap())).unwrap();
    let tools = Tools {
        failure: None,
        remove_stage: false,
        calls: Default::default(),
    };
    let token = CancellationToken::new();
    let mut output = Vec::new();
    cli::execute_with(
        ["better-fonts", "patch", "--font", "Flag"],
        &environment,
        &tools,
        &mut output,
        &token,
    )
    .await
    .unwrap();
    assert_eq!(app.status().unwrap().font.as_deref(), Some("Flag"));
    assert!(!tools.calls.lock().unwrap().iter().any(|v| v == "open"));
    output.clear();
    cli::execute_with(
        ["better-fonts", "status"],
        &environment,
        &tools,
        &mut output,
        &token,
    )
    .await
    .unwrap();
    assert!(String::from_utf8(output).unwrap().contains("Flag"));
    cli::execute_with(
        ["better-fonts", "unpatch", "--no-restart"],
        &environment,
        &tools,
        &mut Vec::new(),
        &token,
    )
    .await
    .unwrap();
    assert!(!app.status().unwrap().patched);
    let human = Environment {
        mode: Mode::Human,
        home: environment.home.clone(),
        config: environment.config.clone(),
        cache: environment.cache.clone(),
        release: BTreeMap::new(),
    };
    let mut preview = Vec::new();
    cli::execute_with(
        ["better-fonts", "--verbose", "patch", "--dry-run"],
        &human,
        &tools,
        &mut preview,
        &token,
    )
    .await
    .unwrap();
    let preview = String::from_utf8(preview).unwrap();
    assert_eq!(
        preview,
        "Would patch Demo [electron] (~/Demo.app) with font \"Per App\"...\nRestart: false\n"
    );
    assert!(!app.status().unwrap().patched);
    for (args, lines) in [
        (
            &["unpatch"][..],
            "Demo (~/Demo.app) is already in its clean unpatched state.\n",
        ),
        (
            &["patch", "--font", ""],
            "Patching Demo [electron] (~/Demo.app) with font \"Per App\"...\nSuccessfully patched Demo!\n",
        ),
        (
            &["unpatch"],
            "Unpatching Demo [electron] (~/Demo.app)...\nSuccessfully unpatched Demo!\n",
        ),
        (
            &["patch", "telegram"],
            "Telegram (/Applications/Telegram.app) is not installed.\n",
        ),
    ] {
        let mut argv = vec!["better-fonts"];
        argv.extend(args);
        let mut output = Vec::new();
        cli::execute_with(argv, &human, &tools, &mut output, &token)
            .await
            .unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), lines);
    }
    let mut records = Vec::new();
    cli::execute_with(
        ["better-fonts", "patch", "demo", "--dry-run"],
        &environment,
        &tools,
        &mut records,
        &token,
    )
    .await
    .unwrap();
    let record: serde_json::Value = serde_json::from_slice(&records).unwrap();
    assert_eq!(record["path"], app.path.to_str().unwrap());
    let archive = app.path.join("Contents/Resources/app.asar");
    fs::rename(&archive, archive.with_extension("hidden")).unwrap();
    for (environment, expected) in [(&human, "Error: "), (&environment, "\"error\":")] {
        let mut output = Vec::new();
        cli::execute_with(
            ["better-fonts", "status"],
            environment,
            &tools,
            &mut output,
            &token,
        )
        .await
        .unwrap();
        assert!(String::from_utf8(output).unwrap().contains(expected));
    }
    fs::rename(archive.with_extension("hidden"), &archive).unwrap();
    let mut none = Vec::new();
    let empty = Environment {
        mode: Mode::Human,
        home: None,
        config: dir.path().join("empty.toml"),
        cache: environment.cache.clone(),
        release: BTreeMap::new(),
    };
    fs::write(&empty.config, "apps=['removed-app']\n").unwrap();
    cli::execute_with(["better-fonts", "patch"], &empty, &tools, &mut none, &token)
        .await
        .unwrap();
    assert_eq!(none, b"No matching applications found to patch.\n");
    let mut missing = Vec::new();
    cli::execute_with(
        ["better-fonts", "patch", "paseo"],
        &environment,
        &tools,
        &mut missing,
        &token,
    )
    .await
    .unwrap();
    assert!(
        String::from_utf8(missing)
            .unwrap()
            .contains("not-installed")
    );
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(matches!(
        cli::execute_with(
            ["better-fonts", "patch"],
            &environment,
            &tools,
            &mut Vec::new(),
            &cancelled
        )
        .await,
        Err(Error::Cancelled)
    ));
    let tools = Tools {
        failure: Some("codesign"),
        remove_stage: false,
        calls: Default::default(),
    };
    let error = cli::execute_with(
        ["better-fonts", "patch"],
        &environment,
        &tools,
        &mut Vec::new(),
        &token,
    )
    .await
    .unwrap_err();
    assert_eq!(cli::exit_status(&error), 1);
    assert_eq!(error.to_string().matches("Demo:").count(), 1);
    let tools = Tools {
        failure: Some("open"),
        remove_stage: false,
        calls: Default::default(),
    };
    let error = cli::execute_with(
        ["better-fonts", "patch", "--restart"],
        &environment,
        &tools,
        &mut Vec::new(),
        &token,
    )
    .await
    .unwrap_err();
    assert_eq!(cli::exit_status(&error), 6);
}

fn pack_asar(path: &Path, files: &[(&str, &[u8], bool)]) {
    let mut root = serde_json::Map::new();
    let mut payload = Vec::new();
    for &(rel, bytes, with_integrity) in files {
        let offset = payload.len().to_string();
        payload.extend_from_slice(bytes);
        let mut entry = json!({
            "size": bytes.len(),
            "offset": offset,
        });
        if with_integrity {
            entry["integrity"] = json!({
                "algorithm": "SHA256",
                "blockSize": 64,
                "hash": "stale-placeholder",
                "blocks": ["stale-placeholder"],
                "vendor": 7,
            });
        }
        let parts: Vec<&str> = rel.split('/').collect();
        let mut current = &mut root;
        for dir in &parts[..parts.len() - 1] {
            let child = current
                .entry((*dir).to_owned())
                .or_insert_with(|| json!({"files": {}}));
            current = child.get_mut("files").unwrap().as_object_mut().unwrap();
        }
        current.insert(parts[parts.len() - 1].to_owned(), entry);
    }
    let header = json!({"custom": {"keep": true}, "files": root});
    let bytes = serde_json::to_vec(&header).unwrap();
    let padded = (bytes.len() + 3) & !3;
    let mut file = fs::File::create(path).unwrap();
    for word in [4, padded as u32 + 8, padded as u32 + 4, bytes.len() as u32] {
        file.write_all(&word.to_le_bytes()).unwrap();
    }
    file.write_all(&bytes).unwrap();
    file.write_all(&vec![0; padded - bytes.len()]).unwrap();
    file.write_all(&payload).unwrap();
}

fn electron_with_files(root: &Path, id: &str, preload: &str, files: &[(&str, &[u8], bool)]) -> App {
    let path = root.join("Claude.app");
    fs::create_dir_all(path.join("Contents/Resources")).unwrap();
    fs::create_dir_all(path.join("Contents/Frameworks/Electron Framework.framework/Versions/A"))
        .unwrap();
    pack_asar(&path.join("Contents/Resources/app.asar"), files);
    let mut wire = better_fonts_cli::fuses::SENTINEL.to_vec();
    wire.extend([1, 5, b'0', b'0', b'0', b'0', b'1']);
    fs::write(
        path.join("Contents/Frameworks/Electron Framework.framework/Versions/A/Electron Framework"),
        wire,
    )
    .unwrap();
    App {
        id: id.into(),
        name: "Claude".into(),
        path,
        process_name: "Claude".into(),
        driver: Driver::Electron,
        asar_path: "app.asar".into(),
        preload_path: preload.into(),
    }
}

#[test]
fn electron_patch_neutralizes_dotted_main_autoupdater_is_idempotent_and_unpatches_cleanly() {
    let dir = temp();
    let pkg = br#"{"name":"claude","main":".vite/build/launcher.js"}"#;
    let launcher = b"\"use strict\";\nconst { autoUpdater, app } = require('electron');\nmodule.exports = { autoUpdater, app };\n";
    let preload = b"console.log('preload');\n";
    let untouched = b"keep-me-intact";
    let app = electron_with_files(
        dir.path(),
        "claude",
        ".vite/build/mainView.js",
        &[
            ("package.json", pkg, true),
            (".vite/build/launcher.js", launcher, true),
            (".vite/build/mainView.js", preload, true),
            ("other.bin", untouched, true),
        ],
    );
    let tools = Tools {
        failure: None,
        remove_stage: false,
        calls: Default::default(),
    };
    let token = CancellationToken::new();
    let cache = dir.path().join("cache");
    let archive_path = app.path.join("Contents/Resources/app.asar");
    #[cfg(target_os = "linux")]
    xattr::set(&archive_path, "user.better-fonts-test", b"keep").unwrap();

    // Patch
    app.apply(
        &Apply {
            font: "Maple Mono",
            patch: true,
            restart: false,
            dry_run: false,
            no_backup: false,
            cache: &cache,
        },
        &tools,
        &token,
    )
    .unwrap();

    let mut archive = Archive::open(&archive_path).unwrap();
    let patched_preload =
        String::from_utf8(archive.extract(".vite/build/mainView.js").unwrap()).unwrap();
    let patched_main =
        String::from_utf8(archive.extract(".vite/build/launcher.js").unwrap()).unwrap();
    assert!(patched_preload.contains("/*fonted-claude-patch*/"));
    assert!(patched_main.starts_with("\"use strict\";\n/*fonted-claude-autoupdate-patch*/"));
    assert!(patched_main.contains("/*fonted-claude-autoupdate-patch-end*/\n"));
    assert_eq!(archive.extract("other.bin").unwrap(), untouched);
    assert_eq!(archive.header()["custom"]["keep"], true);
    let main_integrity =
        &archive.header()["files"][".vite"]["files"]["build"]["files"]["launcher.js"]["integrity"];
    assert_eq!(main_integrity["vendor"], 7);
    assert_ne!(main_integrity["hash"], "stale-placeholder");
    assert_eq!(
        archive.header()["files"]["other.bin"]["integrity"]["hash"],
        "stale-placeholder"
    );

    // Re-patch is idempotent on main and updates font on preload
    app.apply(
        &Apply {
            font: "JetBrains Mono",
            patch: true,
            restart: false,
            dry_run: false,
            no_backup: false,
            cache: &cache,
        },
        &tools,
        &token,
    )
    .unwrap();
    let mut archive = Archive::open(&archive_path).unwrap();
    let repatched_main =
        String::from_utf8(archive.extract(".vite/build/launcher.js").unwrap()).unwrap();
    assert_eq!(repatched_main, patched_main);
    assert_eq!(
        repatched_main
            .matches("/*fonted-claude-autoupdate-patch*/")
            .count(),
        1
    );
    assert_eq!(
        app.status().unwrap().font.as_deref(),
        Some("JetBrains Mono")
    );

    // Unpatch restores both files cleanly
    app.apply(
        &Apply {
            font: "unused",
            patch: false,
            restart: false,
            dry_run: false,
            no_backup: false,
            cache: &cache,
        },
        &tools,
        &token,
    )
    .unwrap();
    assert!(!app.status().unwrap().patched);
    let mut archive = Archive::open(&archive_path).unwrap();
    assert_eq!(archive.extract(".vite/build/mainView.js").unwrap(), preload);
    assert_eq!(
        archive.extract(".vite/build/launcher.js").unwrap(),
        launcher
    );
    assert_eq!(archive.extract("other.bin").unwrap(), untouched);
    #[cfg(target_os = "linux")]
    assert_eq!(
        xattr::get(&archive_path, "user.better-fonts-test").unwrap(),
        Some(b"keep".to_vec())
    );
}

#[test]
fn electron_unpatch_succeeds_on_legacy_preload_only_bundle() {
    let dir = temp();
    let pkg = br#"{"name":"claude","main":"./.vite/build/launcher.js"}"#;
    let launcher = b"const { autoUpdater } = require('electron');\n";
    let legacy_preload =
        better_fonts_cli::injection::inject("console.log('orig');\n", "claude", "Maple Mono")
            .unwrap();
    let app = electron_with_files(
        dir.path(),
        "claude",
        ".vite/build/mainView.js",
        &[
            ("package.json", pkg, false),
            (".vite/build/launcher.js", launcher, true),
            (".vite/build/mainView.js", legacy_preload.as_bytes(), true),
        ],
    );
    let tools = Tools {
        failure: None,
        remove_stage: false,
        calls: Default::default(),
    };
    app.apply(
        &Apply {
            font: "unused",
            patch: false,
            restart: false,
            dry_run: false,
            no_backup: false,
            cache: &dir.path().join("cache"),
        },
        &tools,
        &CancellationToken::new(),
    )
    .unwrap();
    assert!(!app.status().unwrap().patched);
    let mut archive = Archive::open(&app.path.join("Contents/Resources/app.asar")).unwrap();
    assert_eq!(
        archive.extract(".vite/build/mainView.js").unwrap(),
        b"console.log('orig');\n"
    );
    assert_eq!(
        archive.extract(".vite/build/launcher.js").unwrap(),
        launcher
    );
    // Main was untouched, so its original integrity metadata was not unnecessarily rewritten
    assert_eq!(
        archive.header()["files"][".vite"]["files"]["build"]["files"]["launcher.js"]["integrity"]["hash"],
        "stale-placeholder"
    );
}

#[test]
fn electron_patch_handles_esm_cjs_extensionless_same_file_and_missing_or_invalid_main() {
    let tools = Tools {
        failure: None,
        remove_stage: false,
        calls: Default::default(),
    };
    let token = CancellationToken::new();

    // 1. ESM via package.json "type": "module" with extensionless "main": "./dist/main"
    {
        let dir = temp();
        let pkg = br#"{"name":"esm-app","type":"module","main":"./dist/main"}"#;
        let main = b"import { app } from 'electron';\n";
        let preload = b"console.log('p');\n";
        let app = electron_with_files(
            dir.path(),
            "esm",
            "preload.js",
            &[
                ("package.json", pkg, false),
                ("dist/main.js", main, false),
                ("preload.js", preload, false),
            ],
        );
        app.apply(
            &Apply {
                font: "Maple Mono",
                patch: true,
                restart: false,
                dry_run: false,
                no_backup: false,
                cache: &dir.path().join("cache"),
            },
            &tools,
            &token,
        )
        .unwrap();
        let mut archive = Archive::open(&app.path.join("Contents/Resources/app.asar")).unwrap();
        let patched_main = String::from_utf8(archive.extract("dist/main.js").unwrap()).unwrap();
        assert!(patched_main.contains("createRequire"));
        assert!(patched_main.contains("/*fonted-esm-autoupdate-patch*/"));
    }

    // 2. .cjs stays CommonJS even when package.json has "type": "module", and main == preload works
    {
        let dir = temp();
        let pkg = br#"{"name":"same","type":"module","main":"./entry.cjs"}"#;
        let entry = b"console.log('both');\n";
        let app = electron_with_files(
            dir.path(),
            "same",
            "entry.cjs",
            &[("package.json", pkg, false), ("entry.cjs", entry, false)],
        );
        app.apply(
            &Apply {
                font: "Maple Mono",
                patch: true,
                restart: false,
                dry_run: false,
                no_backup: false,
                cache: &dir.path().join("cache"),
            },
            &tools,
            &token,
        )
        .unwrap();
        let mut archive = Archive::open(&app.path.join("Contents/Resources/app.asar")).unwrap();
        let patched = String::from_utf8(archive.extract("entry.cjs").unwrap()).unwrap();
        assert!(patched.contains("/*fonted-same-autoupdate-patch*/"));
        assert!(!patched.contains("createRequire"));
        assert!(patched.contains("/*fonted-same-patch*/"));

        app.apply(
            &Apply {
                font: "unused",
                patch: false,
                restart: false,
                dry_run: false,
                no_backup: false,
                cache: &dir.path().join("cache"),
            },
            &tools,
            &token,
        )
        .unwrap();
        let mut archive = Archive::open(&app.path.join("Contents/Resources/app.asar")).unwrap();
        assert_eq!(archive.extract("entry.cjs").unwrap(), entry);
    }

    // 3. Invalid JSON, missing main, empty main, non-JS main, missing main file, non-UTF-8 main are skipped gracefully
    type GracefulCase<'a> = (&'a [u8], Option<(&'a str, &'a [u8])>);
    let graceful_cases: &[GracefulCase<'_>] = &[
        (b"{not-json", None),
        (br#"{"name":"no-main"}"#, None),
        (br#"{"main":"   "}"#, None),
        (br#"{"main":"missing.js"}"#, None),
        (br#"{"main":"native.node"}"#, Some(("native.node", b"bin"))),
        (
            br#"{"main":"bad.js"}"#,
            Some(("bad.js", &[0xff, 0xfe, 0xfd])),
        ),
    ];
    for (idx, (pkg, extra)) in graceful_cases.iter().enumerate() {
        let dir = temp();
        let preload = b"console.log('ok');\n";
        let mut files: Vec<(&str, &[u8], bool)> =
            vec![("package.json", pkg, false), ("preload.js", preload, false)];
        if let Some((name, data)) = extra {
            files.push((name, data, false));
        }
        let app = electron_with_files(dir.path(), &format!("case-{idx}"), "preload.js", &files);
        app.apply(
            &Apply {
                font: "Maple Mono",
                patch: true,
                restart: false,
                dry_run: false,
                no_backup: false,
                cache: &dir.path().join("cache"),
            },
            &tools,
            &token,
        )
        .unwrap();
        assert_eq!(app.status().unwrap().font.as_deref(), Some("Maple Mono"));
    }

    // 4. Non-UTF-8 preload still fails closed in status()
    {
        let dir = temp();
        let app = electron_with_files(
            dir.path(),
            "bad-preload",
            "preload.js",
            &[("preload.js", &[0xff, 0xfe], false)],
        );
        assert!(app.status().is_err());
    }
}

#[test]
fn restart_waits_for_process_exit_before_replacing_bundle_and_reopening() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct SlowExitRunner {
        app_path: PathBuf,
        preload_path: String,
        app_id: String,
        expect_patched_while_running: bool,
        running_polls: usize,
        polls_seen: AtomicUsize,
        events: Mutex<Vec<String>>,
    }
    impl Runner for SlowExitRunner {
        fn output(
            &self,
            program: &OsStr,
            args: &[OsString],
            _: &CancellationToken,
        ) -> Result<Vec<u8>> {
            let name = program.to_str().unwrap();
            let mut events = self.events.lock().unwrap();
            if name == "pgrep" {
                let poll = self.polls_seen.fetch_add(1, Ordering::SeqCst);
                let expected = [
                    OsString::from("-x"),
                    OsString::from("--"),
                    OsString::from("Claude"),
                ];
                assert_eq!(args, &expected, "unexpected pgrep args: {args:?}");
                // The bundle on disk must not be replaced while the app is still shutting down.
                let mut archive =
                    Archive::open(&self.app_path.join("Contents/Resources/app.asar")).unwrap();
                let preload =
                    String::from_utf8(archive.extract(&self.preload_path).unwrap()).unwrap();
                let is_patched = better_fonts_cli::injection::detect(&preload, &self.app_id)
                    .unwrap()
                    .is_some();
                assert_eq!(
                    is_patched, self.expect_patched_while_running,
                    "bundle was replaced before process exited (poll {poll})"
                );
                if poll < self.running_polls {
                    events.push(format!("pgrep:running:{poll}"));
                    return Ok(b"4242\n".to_vec());
                }
                events.push(format!("pgrep:exited:{poll}"));
                return Err(Error::Process {
                    program: "pgrep".into(),
                    message: "exit status: 1: ".into(),
                });
            }
            events.push(name.into());
            Ok(Vec::new())
        }
    }

    let dir = temp();
    let app = electron_with_files(
        dir.path(),
        "claude",
        "preload.js",
        &[("preload.js", b"console.log('orig');\n", false)],
    );
    let cache = dir.path().join("cache");
    let token = CancellationToken::new();

    // Patch: simulate graceful shutdown spanning 20 polls (>500ms at 50ms/poll).
    let runner = SlowExitRunner {
        app_path: app.path.clone(),
        preload_path: app.preload_path.clone(),
        app_id: app.id.clone(),
        expect_patched_while_running: false,
        running_polls: 20,
        polls_seen: AtomicUsize::new(0),
        events: Mutex::new(Vec::new()),
    };
    app.apply(
        &Apply {
            font: "Maple Mono",
            patch: true,
            restart: true,
            dry_run: false,
            no_backup: false,
            cache: &cache,
        },
        &runner,
        &token,
    )
    .unwrap();
    assert_eq!(runner.polls_seen.load(Ordering::SeqCst), 21);
    let events = runner.events.lock().unwrap();
    let quit_pos = events.iter().position(|e| e == "osascript").unwrap();
    let exited_pos = events.iter().position(|e| e == "pgrep:exited:20").unwrap();
    let open_pos = events.iter().position(|e| e == "open").unwrap();
    assert!(quit_pos < exited_pos && exited_pos < open_pos, "{events:?}");
    assert!(app.status().unwrap().patched);

    // Unpatch shares the same quit-and-settle path.
    let unpatch_runner = SlowExitRunner {
        app_path: app.path.clone(),
        preload_path: app.preload_path.clone(),
        app_id: app.id.clone(),
        expect_patched_while_running: true,
        running_polls: 15,
        polls_seen: AtomicUsize::new(0),
        events: Mutex::new(Vec::new()),
    };
    app.apply(
        &Apply {
            font: "unused",
            patch: false,
            restart: true,
            dry_run: false,
            no_backup: false,
            cache: &cache,
        },
        &unpatch_runner,
        &token,
    )
    .unwrap();
    assert_eq!(unpatch_runner.polls_seen.load(Ordering::SeqCst), 16);
    assert!(!app.status().unwrap().patched);
}

#[test]
fn restart_settle_handles_already_exited_regex_names_cancellation_and_timeout() {
    use better_fonts_cli::process::{SETTLE_POLL_INTERVAL, SETTLE_TIMEOUT, wait_for_exit};
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };

    // 1. App already not running: settles on first pgrep exit-1 with zero sleeps,
    //    and escapes ERE metacharacters in process_name.
    {
        struct AlreadyExited {
            polls: AtomicUsize,
            sleeps: AtomicUsize,
            pgrep_args: Mutex<Vec<Vec<OsString>>>,
        }
        impl Runner for AlreadyExited {
            fn output(
                &self,
                program: &OsStr,
                args: &[OsString],
                _: &CancellationToken,
            ) -> Result<Vec<u8>> {
                if program == "pgrep" {
                    self.polls.fetch_add(1, Ordering::SeqCst);
                    self.pgrep_args.lock().unwrap().push(args.to_vec());
                    return Err(Error::Process {
                        program: "pgrep".into(),
                        message: "exit status: 1: ".into(),
                    });
                }
                Ok(Vec::new())
            }
            fn sleep(&self, _: Duration, token: &CancellationToken) -> Result<()> {
                self.sleeps.fetch_add(1, Ordering::SeqCst);
                if token.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                Ok(())
            }
        }
        let dir = temp();
        let mut app = electron(dir.path());
        app.process_name = "Foo.Bar (Beta)+1".into();
        let runner = AlreadyExited {
            polls: AtomicUsize::new(0),
            sleeps: AtomicUsize::new(0),
            pgrep_args: Mutex::new(Vec::new()),
        };
        app.apply(
            &Apply {
                font: "Maple Mono",
                patch: true,
                restart: true,
                dry_run: false,
                no_backup: false,
                cache: &dir.path().join("cache"),
            },
            &runner,
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(runner.polls.load(Ordering::SeqCst), 1);
        assert_eq!(runner.sleeps.load(Ordering::SeqCst), 0);
        assert_eq!(
            runner.pgrep_args.lock().unwrap().as_slice(),
            &[vec![
                OsString::from("-x"),
                OsString::from("--"),
                OsString::from("Foo\\.Bar \\(Beta\\)\\+1"),
            ]]
        );
        // Empty process name returns immediately without calling pgrep.
        wait_for_exit(
            &runner,
            "",
            SETTLE_TIMEOUT,
            SETTLE_POLL_INTERVAL,
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(runner.polls.load(Ordering::SeqCst), 1);
    }

    // 2. Cancellation during pgrep probe aborts before replacing or reopening.
    {
        struct CancelInPgrep {
            polls: AtomicUsize,
            opened: AtomicUsize,
        }
        impl Runner for CancelInPgrep {
            fn output(
                &self,
                program: &OsStr,
                _: &[OsString],
                token: &CancellationToken,
            ) -> Result<Vec<u8>> {
                if program == "pgrep" {
                    let poll = self.polls.fetch_add(1, Ordering::SeqCst);
                    if poll == 2 {
                        token.cancel();
                        return Err(Error::Cancelled);
                    }
                    return Ok(b"1111\n".to_vec());
                }
                if program == "open" {
                    self.opened.fetch_add(1, Ordering::SeqCst);
                }
                Ok(Vec::new())
            }
        }
        let dir = temp();
        let app = electron(dir.path());
        let runner = CancelInPgrep {
            polls: AtomicUsize::new(0),
            opened: AtomicUsize::new(0),
        };
        let err = app
            .apply(
                &Apply {
                    font: "Maple Mono",
                    patch: true,
                    restart: true,
                    dry_run: false,
                    no_backup: false,
                    cache: &dir.path().join("cache"),
                },
                &runner,
                &CancellationToken::new(),
            )
            .unwrap_err();
        assert!(matches!(err, Error::Cancelled));
        assert!(!app.status().unwrap().patched);
        assert_eq!(runner.opened.load(Ordering::SeqCst), 0);
    }

    // 3. Cancellation during polling sleep aborts before replacing or reopening.
    {
        struct CancelInSleep {
            sleeps: AtomicUsize,
            opened: AtomicUsize,
        }
        impl Runner for CancelInSleep {
            fn output(
                &self,
                program: &OsStr,
                _: &[OsString],
                _: &CancellationToken,
            ) -> Result<Vec<u8>> {
                if program == "pgrep" {
                    return Ok(b"2222\n".to_vec());
                }
                if program == "open" {
                    self.opened.fetch_add(1, Ordering::SeqCst);
                }
                Ok(Vec::new())
            }
            fn sleep(&self, _: Duration, token: &CancellationToken) -> Result<()> {
                if self.sleeps.fetch_add(1, Ordering::SeqCst) == 1 {
                    token.cancel();
                    return Err(Error::Cancelled);
                }
                Ok(())
            }
        }
        let dir = temp();
        let app = electron(dir.path());
        let runner = CancelInSleep {
            sleeps: AtomicUsize::new(0),
            opened: AtomicUsize::new(0),
        };
        let err = app
            .apply(
                &Apply {
                    font: "Maple Mono",
                    patch: true,
                    restart: true,
                    dry_run: false,
                    no_backup: false,
                    cache: &dir.path().join("cache"),
                },
                &runner,
                &CancellationToken::new(),
            )
            .unwrap_err();
        assert!(matches!(err, Error::Cancelled));
        assert!(!app.status().unwrap().patched);
        assert_eq!(runner.opened.load(Ordering::SeqCst), 0);
    }

    // 4. Hung app exceeding the bounded timeout stops polling cleanly and proceeds to replace + open.
    {
        struct HungRunner {
            polls: AtomicUsize,
            sleeps: AtomicUsize,
            opened: AtomicUsize,
        }
        impl Runner for HungRunner {
            fn output(
                &self,
                program: &OsStr,
                _: &[OsString],
                _: &CancellationToken,
            ) -> Result<Vec<u8>> {
                if program == "pgrep" {
                    self.polls.fetch_add(1, Ordering::SeqCst);
                    return Ok(b"9999\n".to_vec());
                }
                if program == "open" {
                    self.opened.fetch_add(1, Ordering::SeqCst);
                }
                Ok(Vec::new())
            }
            fn sleep(&self, _: Duration, _: &CancellationToken) -> Result<()> {
                self.sleeps.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }
        let dir = temp();
        let app = electron(dir.path());
        let runner = HungRunner {
            polls: AtomicUsize::new(0),
            sleeps: AtomicUsize::new(0),
            opened: AtomicUsize::new(0),
        };
        app.apply(
            &Apply {
                font: "Maple Mono",
                patch: true,
                restart: true,
                dry_run: false,
                no_backup: false,
                cache: &dir.path().join("cache"),
            },
            &runner,
            &CancellationToken::new(),
        )
        .unwrap();
        let expected_polls =
            (SETTLE_TIMEOUT.as_millis() / SETTLE_POLL_INTERVAL.as_millis()) as usize;
        assert_eq!(runner.polls.load(Ordering::SeqCst), expected_polls);
        assert_eq!(runner.sleeps.load(Ordering::SeqCst), expected_polls - 1);
        assert_eq!(runner.opened.load(Ordering::SeqCst), 1);
        assert!(app.status().unwrap().patched);
    }
}
