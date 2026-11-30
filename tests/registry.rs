use better_fonts_cli::{
    app::{self, Driver},
    config::{Config, CustomApp},
};
use std::fs;
fn temp() -> tempfile::TempDir {
    tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap()
}
#[test]
fn builtins_use_actual_installations_and_architecture_archive_then_standard_fallback() {
    let dir = temp();
    let apps = dir.path().join("Applications");
    let home = dir.path().join("home");
    fs::create_dir_all(apps.join("rekordbox 6/rekordbox.app")).unwrap();
    for name in ["ChatGPT", "Amp", "Orca", "Claude"] {
        fs::create_dir_all(home.join(format!("Applications/{name}.app"))).unwrap();
    }
    fs::create_dir_all(apps.join("Slack.app/Contents/Resources")).unwrap();
    fs::write(
        apps.join("Slack.app/Contents/Resources/app.asar"),
        b"fixture",
    )
    .unwrap();
    let cfg = Config::default();
    let registry = app::registry(&cfg, &apps, Some(&home)).unwrap();
    assert_eq!(
        registry
            .iter()
            .map(|a| (a.id.as_str(), a.driver.to_string(), a.preload_path.as_str()))
            .collect::<Vec<_>>(),
        [
            ("paseo", "electron", "dist/preload.js"),
            ("signal", "electron", "preload.bundle.js"),
            ("slack", "electron", "dist/preload.bundle.js"),
            ("rekordbox", "native-hook", ""),
            ("engine-dj", "native-hook", ""),
            ("telegram", "native-hook", ""),
            ("chatgpt", "native-hook", ""),
            ("amp", "native-hook", ""),
            ("orca", "electron", "out/preload/index.js"),
            ("claude", "electron", ".vite/build/mainView.js"),
        ]
        .map(|(id, driver, preload)| (id, driver.to_owned(), preload))
    );
    assert!(
        registry
            .iter()
            .find(|a| a.id == "rekordbox")
            .unwrap()
            .path
            .ends_with("rekordbox 6/rekordbox.app")
    );
    assert_eq!(
        registry
            .iter()
            .filter(|a| a.path.starts_with(&home))
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        ["chatgpt", "amp", "orca", "claude"]
    );
    assert_eq!(
        registry
            .iter()
            .find(|a| a.id == "slack")
            .unwrap()
            .asar_path
            .to_str(),
        Some("app.asar")
    );
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else {
        "arm64"
    };
    fs::write(
        apps.join(format!("Slack.app/Contents/Resources/app-{arch}.asar")),
        b"fixture",
    )
    .unwrap();
    assert_eq!(
        app::registry(&cfg, &apps, None)
            .unwrap()
            .iter()
            .find(|a| a.id == "slack")
            .unwrap()
            .asar_path
            .to_str(),
        Some(format!("app-{arch}.asar").as_str())
    );
    let selected = app::select(&registry, &[" SLACK ".into(), "Slack".into()], &cfg, None).unwrap();
    assert_eq!(selected.len(), 1);
    let slack = registry.iter().find(|app| app.id == "slack").unwrap();
    assert_eq!(
        app::select(
            &registry,
            &[slack.path.to_str().unwrap().to_uppercase()],
            &cfg,
            None
        )
        .unwrap()[0]
            .id,
        "slack"
    );
    assert!(
        app::select(&registry, &["all".into()], &cfg, Some(Driver::NativeHook))
            .unwrap()
            .iter()
            .all(|a| a.driver == Driver::NativeHook)
    );
    assert_eq!(
        app::select(
            &registry,
            &[],
            &Config {
                apps: vec!["signal".into()],
                ..cfg.clone()
            },
            None
        )
        .unwrap()[0]
            .id,
        "signal"
    );
    assert!(app::select(&registry, &["missing-not-real".into()], &cfg, None).is_err());
    let configured = Config {
        apps: vec!["Engine DJ".into(), "removed-app".into()],
        ..cfg.clone()
    };
    let selected = app::select(&registry, &[], &configured, None).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].id, "engine-dj");
    let slashed = format!("{}/", slack.path.display());
    assert_eq!(
        app::select(&registry, &[slashed], &cfg, None).unwrap()[0].id,
        "slack"
    );
}
#[test]
fn custom_apps_validate_identity_driver_and_required_layout_and_arbitrary_paths_are_discovered() {
    let dir = temp();
    let applications = dir.path().join("Applications");
    let path = dir.path().join("Custom.app");
    fs::create_dir_all(path.join("Contents/Resources")).unwrap();
    fs::write(path.join("Contents/Resources/other.asar"), b"data").unwrap();
    let mut cfg = Config {
        custom_apps: vec![CustomApp {
            id: "custom".into(),
            name: "Custom".into(),
            path: path.clone(),
            process_name: "Custom".into(),
            preload_path: "preload.js".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let registry = app::registry(&cfg, &applications, None).unwrap();
    assert_eq!(
        registry.last().unwrap().asar_path.to_str(),
        Some("app.asar")
    );
    let selected = app::select(&[], &[path.display().to_string()], &cfg, None).unwrap();
    assert_eq!(selected[0].asar_path.to_str(), Some("other.asar"));
    assert_eq!(selected[0].driver, Driver::Electron);
    fs::write(path.join("Contents/Resources/second.asar"), b"data").unwrap();
    assert!(app::select(&[], &[path.display().to_string()], &cfg, None).is_err());
    fs::write(path.join("Contents/Resources/app.asar"), b"data").unwrap();
    let selected = app::select(&[], &[path.display().to_string()], &cfg, None).unwrap();
    assert_eq!(selected[0].asar_path.to_str(), Some("app.asar"));
    let spaced = dir.path().join("Some Thing.app");
    fs::create_dir_all(&spaced).unwrap();
    let selected = app::select(&[], &[format!("{}/", spaced.display())], &cfg, None).unwrap();
    assert_eq!(selected[0].id, "some thing");
    cfg.custom_apps[0].id = "slack".into();
    let registry = app::registry(&cfg, &applications, None).unwrap();
    let selected = app::select(&registry, &["slack".into()], &cfg, None).unwrap();
    assert_eq!(selected[0].name, "Slack");
    cfg.custom_apps[0].id = "bad*/id".into();
    assert!(app::registry(&cfg, &applications, None).is_err());
    cfg.custom_apps[0].id = "custom".into();
    cfg.custom_apps[0].driver = "wrong".into();
    assert!(app::registry(&cfg, &applications, None).is_err());
    cfg.custom_apps[0].driver = "Native-Hook".into();
    assert_eq!(
        app::registry(&cfg, &applications, None)
            .unwrap()
            .last()
            .unwrap()
            .driver,
        Driver::NativeHook
    );
    cfg.custom_apps[0].driver.clear();
    cfg.custom_apps[0].preload_path.clear();
    assert!(app::registry(&cfg, &applications, None).is_err());
    fs::remove_dir_all(path.join("Contents/Resources")).unwrap();
    assert_eq!(
        app::select(&[], &[path.display().to_string()], &Config::default(), None).unwrap()[0]
            .driver,
        Driver::NativeHook
    );
}
