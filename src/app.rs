use crate::{
    Error, Result,
    archive::Archive,
    injection, invalid, native,
    process::{Runner, check, run},
    transaction,
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Driver {
    Electron,
    NativeHook,
}
impl std::str::FromStr for Driver {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "" | "electron" => Ok(Self::Electron),
            "native-hook" => Ok(Self::NativeHook),
            _ => Err(invalid(format!("unknown driver: {s}"))),
        }
    }
}
impl std::fmt::Display for Driver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(match self {
            Self::Electron => "electron",
            Self::NativeHook => "native-hook",
        })
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub process_name: String,
    pub driver: Driver,
    pub asar_path: PathBuf,
    pub preload_path: String,
}
#[derive(Debug, Serialize)]
pub struct Status {
    pub installed: bool,
    pub patched: bool,
    pub font: Option<String>,
}
pub struct Apply<'a> {
    pub font: &'a str,
    pub patch: bool,
    pub restart: bool,
    pub dry_run: bool,
    /// Drop the redundant executable backup of a native application.
    pub no_backup: bool,
    pub cache: &'a Path,
}
fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}
fn resolve_electron_main(archive: &mut Archive) -> Result<Option<(String, injection::ModuleKind)>> {
    if !archive.contains("package.json") {
        return Ok(None);
    }
    let bytes = archive.extract("package.json")?;
    let Ok(pkg) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Ok(None);
    };
    let Some(raw) = pkg.get("main").and_then(serde_json::Value::as_str) else {
        return Ok(None);
    };
    let normalized = raw.trim().replace('\\', "/");
    let trimmed = normalized.trim_start_matches("./").trim_start_matches('/');
    if trimmed.is_empty() {
        return Ok(None);
    }
    let has_js_ext =
        trimmed.ends_with(".js") || trimmed.ends_with(".cjs") || trimmed.ends_with(".mjs");
    let candidates = if has_js_ext {
        vec![trimmed.to_owned()]
    } else {
        vec![
            format!("{trimmed}.js"),
            format!("{trimmed}.cjs"),
            format!("{trimmed}.mjs"),
            format!("{trimmed}/index.js"),
        ]
    };
    let Some(path) = candidates.into_iter().find(|c| archive.contains(c)) else {
        return Ok(None);
    };
    let is_module = pkg.get("type").and_then(serde_json::Value::as_str) == Some("module");
    let kind = if path.ends_with(".cjs") {
        injection::ModuleKind::CommonJs
    } else if path.ends_with(".mjs") || is_module {
        injection::ModuleKind::Esm
    } else {
        injection::ModuleKind::CommonJs
    };
    Ok(Some((path, kind)))
}
impl App {
    fn archive_path(&self, bundle: &Path) -> Result<PathBuf> {
        if !safe_relative(&self.asar_path) {
            return Err(invalid(
                "ASAR path must be relative to Contents/Resources without parent traversal",
            ));
        }
        let path = bundle.join("Contents/Resources").join(&self.asar_path);
        let actual = fs::canonicalize(&path)?;
        if !actual.starts_with(fs::canonicalize(bundle)?) {
            return Err(invalid("ASAR path escapes application bundle"));
        }
        Ok(actual)
    }
    pub fn status(&self) -> Result<Status> {
        match fs::metadata(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Status {
                    installed: false,
                    patched: false,
                    font: None,
                });
            }
            Err(e) => return Err(e.into()),
            Ok(m) if !m.is_dir() => return Err(invalid("application is not a directory")),
            _ => {}
        }
        let (patched, font) = match self.driver {
            Driver::NativeHook => native::status(&self.path)?,
            Driver::Electron => {
                let mut archive = Archive::open(&self.archive_path(&self.path)?)?;
                let data = archive.extract(&self.preload_path)?;
                let text = std::str::from_utf8(&data)
                    .map_err(|_| invalid("preload is not UTF-8 JavaScript"))?;
                let font = injection::detect(text, &self.id)?;
                (font.is_some(), font)
            }
        };
        Ok(Status {
            installed: true,
            patched,
            font,
        })
    }
    pub fn apply(
        &self,
        options: &Apply<'_>,
        runner: &dyn Runner,
        token: &CancellationToken,
    ) -> Result<()> {
        check(token)?;
        let status = self.status()?;
        if !status.installed {
            return Err(invalid(format!(
                "application is not installed: {}",
                self.path.display()
            )));
        }
        if !options.patch && !status.patched {
            return Ok(());
        }
        if options.dry_run {
            return Ok(());
        }
        let original = fs::canonicalize(&self.path)?;
        let _lock = transaction::lock(&original)?;
        let stage = tempfile::Builder::new()
            .prefix(".better-fonts-stage-")
            .tempdir_in(original.parent().unwrap())?;
        let staged = stage.path().join(original.file_name().unwrap());
        let identity = transaction::identity(&original)?;
        transaction::copy_bundle(&original, &staged, options.cache, token)?;
        match self.driver {
            Driver::NativeHook => native::transform(&staged, options, runner, token)?,
            Driver::Electron => {
                let mut archive = Archive::open(&self.archive_path(&staged)?)?;
                let data = archive.extract(&self.preload_path)?;
                let text = std::str::from_utf8(&data)
                    .map_err(|_| invalid("preload is not UTF-8 JavaScript"))?;
                let mut preload = if options.patch {
                    injection::inject(text, &self.id, options.font)?
                } else {
                    injection::strip(text, &self.id)?
                };
                if let Some((main_path, kind)) = resolve_electron_main(&mut archive)? {
                    if main_path == self.preload_path {
                        preload = if options.patch {
                            injection::inject_autoupdate(&preload, &self.id, kind)?
                        } else {
                            injection::strip_autoupdate(&preload, &self.id)?
                        };
                        archive.replace(&self.preload_path, preload.as_bytes())?;
                    } else {
                        let main_bytes = archive.extract(&main_path)?;
                        if let Ok(main_text) = std::str::from_utf8(&main_bytes) {
                            let updated = if options.patch {
                                injection::inject_autoupdate(main_text, &self.id, kind)?
                            } else {
                                injection::strip_autoupdate(main_text, &self.id)?
                            };
                            if updated != main_text {
                                archive.replace_many(&[
                                    (self.preload_path.as_str(), preload.as_bytes()),
                                    (main_path.as_str(), updated.as_bytes()),
                                ])?;
                            } else {
                                archive.replace(&self.preload_path, preload.as_bytes())?;
                            }
                        } else {
                            archive.replace(&self.preload_path, preload.as_bytes())?;
                        }
                    }
                } else {
                    archive.replace(&self.preload_path, preload.as_bytes())?;
                }
                crate::fuses::disable(&crate::fuses::framework_binary(&staged)?)?;
            }
        }
        run(
            runner,
            "codesign",
            &[
                "--force".into(),
                "--deep".into(),
                "--sign".into(),
                "-".into(),
                staged.as_os_str().into(),
            ],
            token,
        )?;
        if options.restart && !self.process_name.is_empty() {
            run(
                runner,
                "osascript",
                &[
                    "-e".into(),
                    "on run argv\n tell application (item 1 of argv) to quit\nend run".into(),
                    self.process_name.clone().into(),
                ],
                token,
            )?;
            // Wait for the application process to actually exit before replacing the bundle.
            runner.settle(&self.process_name, token)?;
        }
        let published = transaction::replace(&original, &staged, &identity, token);
        if matches!(published, Err(Error::Cancelled)) || !options.restart {
            return published;
        }
        // An application that was quit comes back even when it was not replaced.
        let started = self.start(runner, token);
        published?;
        started.map_err(|e| Error::Committed(format!("application restart failed: {e}")))
    }
    fn start(&self, runner: &dyn Runner, token: &CancellationToken) -> Result<()> {
        if !self.process_name.is_empty() {
            run(
                runner,
                "open",
                &["-a".into(), self.process_name.clone().into()],
                token,
            )?;
        }
        Ok(())
    }
}
mod registry;
pub use registry::{registry, select};
