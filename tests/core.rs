use better_fonts_cli::{
    archive::Archive,
    config::Config,
    injection::{self, ModuleKind},
};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path, process::Command};

fn fixture(path: &Path, header: Value, payload: &[u8]) {
    let json = serde_json::to_vec(&header).unwrap();
    let padded = (json.len() + 3) & !3;
    let mut f = fs::File::create(path).unwrap();
    for n in [4, padded as u32 + 8, padded as u32 + 4, json.len() as u32] {
        f.write_all(&n.to_le_bytes()).unwrap();
    }
    f.write_all(&json).unwrap();
    f.write_all(&vec![0; padded - json.len()]).unwrap();
    f.write_all(payload).unwrap();
}

#[test]
fn archive_replace_preserves_metadata_unpacked_links_empty_directories_and_integrity() {
    let dir = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap();
    let path = dir.path().join("app.asar");
    fixture(
        &path,
        json!({"custom":{"value":3},"files":{
            "preload.js":{"size":3,"offset":"0","executable":true,"vendor":9,"integrity":{"algorithm":"SHA256","blockSize":2,"hash":"old","blocks":[],"vendor":4}},
            "data":{"size":4,"offset":"3","integrity":{"hash":"untouched"}},
            "empty":{"files":{}},"link":{"link":"data"},"external":{"unpacked":true,"size":99}
        }}),
        b"oldDATA",
    );
    let mut archive = Archive::open(&path).unwrap();
    assert_eq!(archive.extract("data").unwrap(), b"DATA");
    archive.replace("preload.js", b"changed").unwrap();
    let mut result = Archive::open(&path).unwrap();
    assert_eq!(result.extract("preload.js").unwrap(), b"changed");
    assert_eq!(result.extract("data").unwrap(), b"DATA");
    assert_eq!(result.header()["custom"]["value"], 3);
    assert_eq!(result.header()["files"]["preload.js"]["vendor"], 9);
    assert_eq!(
        result.header()["files"]["preload.js"]["integrity"]["vendor"],
        4
    );
    assert_eq!(
        result.header()["files"]["preload.js"]["integrity"]["blocks"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(
        result.header()["files"]["data"]["integrity"]["hash"],
        "untouched"
    );
    assert_eq!(result.header()["files"]["empty"], json!({"files":{}}));
    assert!(result.extract("external").is_err());
    assert!(result.extract("link").is_err());
    assert!(result.replace("missing", b"bad").is_err());
}

#[test]
fn malformed_archive_is_rejected_without_modifying_bytes() {
    let dir = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap();
    let path = dir.path().join("app.asar");
    for header in [
        json!({"files":{"a":{"size":-1,"offset":"0"}}}),
        json!({"files":{"a":{"size":5,"offset":"9999999999999999999999999"}}}),
        json!({"files":{"../a":{"size":0,"offset":"0"}}}),
        json!({"files":{"a":{"size":4,"offset":"0"}}}),
    ] {
        fixture(&path, header, b"x");
        let before = fs::read(&path).unwrap();
        assert!(Archive::open(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    fs::write(&path, b"bad").unwrap();
    assert!(Archive::open(&path).is_err());
}

#[test]
fn injection_roundtrips_exact_preload_and_escapes_font_without_deleting_other_code() {
    let original = "const unrelated='font-family: wrong';\n\n";
    let font = "Quote\"\\\n');throw new Error('bad');/*";
    let patched = injection::inject(original, "demo", font).unwrap();
    assert_eq!(
        injection::detect(&patched, "demo").unwrap(),
        Some(font.to_owned())
    );
    assert_eq!(injection::inject(&patched, "demo", font).unwrap(), patched);
    assert_eq!(injection::strip(&patched, "demo").unwrap(), original);
    assert_eq!(
        injection::strip("/*fonted-demo-patch*/unrelated();", "demo").unwrap(),
        "/*fonted-demo-patch*/unrelated();"
    );
    assert!(injection::inject(original, "bad*/id", font).is_err());
    assert!(injection::inject(original, "demo", "bad\0font").is_err());
}

#[test]
fn existing_electron_patch_is_detected_replaced_and_removed_without_neighboring_code_loss() {
    let original = "const earlier='font-family: wrong';";
    let css = "*:not([data-cds*=\"Icon\"]):not([data-cds*=\"Icon\"] *):not([class*=\"icon\" i]):not([class*=\"Icon\"]):not([data-icon]):not(i):not(svg):not(svg *) { font-family: \"Old Font\", monospace !important; } [data-cds*=\"Icon\"], [data-cds*=\"Icon\"] * { font-family: var(--font-anthropicons, Anthropicons-Variable), sans-serif !important; }";
    let patched = format!(
        "{original}\n;/*fonted-demo-patch*/(function(){{document.addEventListener(\"DOMContentLoaded\",function(){{var s=document.createElement(\"style\");s.textContent='{css}{}",
        "';document.head.appendChild(s)})})();\n"
    );
    assert_eq!(
        injection::detect(&patched, "demo").unwrap().as_deref(),
        Some("Old Font")
    );
    assert_eq!(injection::strip(&patched, "demo").unwrap(), original);
    let replaced = injection::inject(&patched, "demo", "New Font").unwrap();
    assert_eq!(
        injection::detect(&replaced, "demo").unwrap().as_deref(),
        Some("New Font")
    );
    assert_eq!(replaced.matches("fonted-demo-patch*/").count(), 1);
}

#[test]
fn config_defaults_overrides_and_creation_preserve_existing_configuration() {
    let dir = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap();
    let path = dir.path().join("nested/config.toml");
    let default = Config::ensure(&path).unwrap();
    assert!(default.matches("slack"));
    fs::write(&path,"font='Global'\napps=[' Slack ']\nrestart=false\n[apps_config.slack]\nfont='Per App'\nrestart=true\n").unwrap();
    let cfg = Config::ensure(&path).unwrap();
    assert!(cfg.matches("SLACK"));
    assert!(!cfg.matches("signal"));
    assert_eq!(cfg.font_for("slack", None), "Per App");
    assert_eq!(cfg.font_for("slack", Some("Flag")), "Flag");
    assert!(cfg.restart_for("slack", None));
    assert!(!cfg.restart_for("signal", None));
    assert!(!cfg.restart_for("slack", Some(false)));
    cfg.save(&path).unwrap();
    assert_eq!(Config::load(&path).unwrap().font, "Global");
    fs::write(&path, "[not valid").unwrap();
    assert!(Config::ensure(&path).is_err());
    fs::write(
        &path,
        "font=''\napps=[]\nrestart=false\n[apps_config.demo]\nfont='  '\n",
    )
    .unwrap();
    let config = Config::load(&path).unwrap();
    assert_eq!(config.font_for("demo", None), "Maple Mono Normal NF");
    assert!(config.matches("anything"));
    assert!(!config.restart_for("demo", None));
    let blank = Config {
        font: "   ".into(),
        ..Config::default()
    };
    assert_eq!(blank.font_for("demo", None), "Maple Mono Normal NF");
    let obstructed = dir.path().join("not-a-directory");
    fs::write(&obstructed, b"file").unwrap();
    assert!(Config::ensure(&obstructed.join("config")).is_err());
}

#[test]
fn malformed_injections_fail_closed_and_existing_js_escapes_are_parsed() {
    for text in [
        "\n;/*fonted-demo-patch*/(function(){var __better_fonts_font=\"Font\";",
        "\n;/*fonted-demo-patch*/(function(){document.addEventListener(\"DOMContentLoaded\",function(){var s=document.createElement(\"style\");s.textContent='broken\\x';document.head.appendChild(s)})})();\n",
        "\n;/*fonted-demo-patch*/(function(){document.addEventListener(\"DOMContentLoaded\",function(){var s=document.createElement(\"style\");s.textContent='unterminated",
    ] {
        assert!(injection::strip(text, "demo").is_err());
    }
    let prefix = "\n;/*fonted-demo-patch*/(function(){document.addEventListener(\"DOMContentLoaded\",function(){var s=document.createElement(\"style\");s.textContent='";
    let snippet = format!(
        "{prefix}* {{ font-family: \"O\\'Brien\\\\Mono\\n\", monospace !important; }}{}",
        "';document.head.appendChild(s)})})();\n"
    );
    assert_eq!(
        injection::detect(&snippet, "demo").unwrap().as_deref(),
        Some("O'Brien\\Mono\n")
    );
    assert_eq!(injection::strip(&snippet, "demo").unwrap(), "");
}

#[test]
fn archive_replace_many_updates_multiple_entries_atomically_and_validates_inputs() {
    let dir = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap();
    let path = dir.path().join("app.asar");
    fixture(
        &path,
        json!({"files":{
            "a.js":{"size":1,"offset":"0","integrity":{"algorithm":"SHA256","blockSize":4,"hash":"old-a","blocks":[]}},
            "b.js":{"size":1,"offset":"1","integrity":{"algorithm":"SHA256","blockSize":4,"hash":"old-b","blocks":[]}},
            "c.js":{"size":1,"offset":"2","integrity":{"algorithm":"SHA256","blockSize":4,"hash":"untouched","blocks":[]}}
        }}),
        b"ABC",
    );
    let mut archive = Archive::open(&path).unwrap();
    archive.replace_many(&[]).unwrap();
    assert_eq!(archive.extract("a.js").unwrap(), b"A");
    assert!(
        archive
            .replace_many(&[("a.js", b"1"), ("a.js", b"2")])
            .is_err()
    );
    assert!(
        archive
            .replace_many(&[("a.js", b"1"), ("missing.js", b"2")])
            .is_err()
    );
    assert_eq!(archive.extract("a.js").unwrap(), b"A");

    archive
        .replace_many(&[("a.js", b"hello-a"), ("b.js", b"world-b")])
        .unwrap();
    let mut reopened = Archive::open(&path).unwrap();
    assert!(reopened.contains("a.js"));
    assert!(!reopened.contains("missing.js"));
    assert_eq!(
        reopened.files().collect::<Vec<_>>(),
        vec!["a.js", "b.js", "c.js"]
    );
    assert_eq!(reopened.extract("a.js").unwrap(), b"hello-a");
    assert_eq!(reopened.extract("b.js").unwrap(), b"world-b");
    assert_eq!(reopened.extract("c.js").unwrap(), b"C");
    assert_ne!(
        reopened.header()["files"]["a.js"]["integrity"]["hash"],
        "old-a"
    );
    assert_ne!(
        reopened.header()["files"]["b.js"]["integrity"]["hash"],
        "old-b"
    );
    assert_eq!(
        reopened.header()["files"]["c.js"]["integrity"]["hash"],
        "untouched"
    );

    // Unsupported integrity algorithm and invalid blockSize fail cleanly
    let bad_alg = dir.path().join("bad-alg.asar");
    fixture(
        &bad_alg,
        json!({"files":{"a.js":{"size":1,"offset":"0","integrity":{"algorithm":"MD5","blockSize":4,"hash":"x","blocks":[]}}}}),
        b"A",
    );
    assert!(
        Archive::open(&bad_alg)
            .unwrap()
            .replace("a.js", b"B")
            .is_err()
    );

    let bad_bs = dir.path().join("bad-bs.asar");
    fixture(
        &bad_bs,
        json!({"files":{"a.js":{"size":1,"offset":"0","integrity":{"algorithm":"SHA256","blockSize":0,"hash":"x","blocks":[]}}}}),
        b"A",
    );
    assert!(
        Archive::open(&bad_bs)
            .unwrap()
            .replace("a.js", b"B")
            .is_err()
    );
}

#[test]
fn autoupdate_injection_roundtrips_prologues_handles_cjs_esm_and_fails_closed() {
    let cases = [
        ("const e = require('electron');\n", 0usize),
        ("\"use strict\";\nconst e = require('electron');\n", 14),
        ("'use strict';\r\nconst e = require('electron');\n", 15),
        ("\"use strict\";var e=require('electron');", 13),
        ("'use strict'\nvar e=require('electron');", 13),
        ("'use strict'\r\nvar e=require('electron');", 14),
        ("\"use strict\"", 12),
        ("\"use strict\" + 'x';\n", 0),
        ("#!/usr/bin/env node\n\"use strict\";\nconst x = 1;\n", 34),
        ("\u{feff}\"use strict\";\nconst x = 1;\n", 17),
        (
            "// banner\n/* block */\n\"use strict\";\nconst x = 1;\n",
            36,
        ),
        ("// comment only without newline", 0),
        ("/* unterminated comment", 0),
    ];
    for (original, expected_offset) in cases {
        for kind in [ModuleKind::CommonJs, ModuleKind::Esm] {
            let patched = injection::inject_autoupdate(original, "claude", kind).unwrap();
            assert!(injection::has_autoupdate(&patched, "claude").unwrap());
            assert!(
                patched[expected_offset..].starts_with("/*fonted-claude-autoupdate-patch*/"),
                "unexpected offset for {original:?}: {patched:?}"
            );
            assert_eq!(
                injection::inject_autoupdate(&patched, "claude", kind).unwrap(),
                patched
            );
            assert_eq!(
                injection::strip_autoupdate(&patched, "claude").unwrap(),
                original
            );
        }
    }
    // Switching between CJS and ESM replaces cleanly without duplicating markers.
    let cjs = injection::inject_autoupdate("const x = 1;\n", "demo", ModuleKind::CommonJs).unwrap();
    let esm = injection::inject_autoupdate(&cjs, "demo", ModuleKind::Esm).unwrap();
    assert_eq!(esm.matches("/*fonted-demo-autoupdate-patch*/").count(), 1);
    assert_eq!(
        injection::strip_autoupdate(&esm, "demo").unwrap(),
        "const x = 1;\n"
    );

    // Stray comment is not touched; truncated marker fails closed; invalid ID is rejected.
    let stray = "/*fonted-demo-autoupdate-patch*/unrelated();";
    assert!(!injection::has_autoupdate(stray, "demo").unwrap());
    assert_eq!(injection::strip_autoupdate(stray, "demo").unwrap(), stray);
    assert!(
        injection::strip_autoupdate(
            "/*fonted-demo-autoupdate-patch*/;(function(){var __better_fonts_au=1;",
            "demo"
        )
        .is_err()
    );
    assert!(injection::inject_autoupdate("x", "bad*/id", ModuleKind::CommonJs).is_err());
    assert!(injection::inject_autoupdate("x", "", ModuleKind::CommonJs).is_err());
}

#[test]
fn autoupdate_shim_executes_cleanly_and_neutralizes_electron_autoupdater_in_node() {
    if Command::new("node").arg("--version").output().is_err() {
        return;
    }
    let dir = tempfile::tempdir_in(concat!(env!("CARGO_MANIFEST_DIR"), "/.tmp")).unwrap();

    // 1. CommonJS execution test (covers prototype methods, lazy getters, electron/main, frozen fallback, strict mode)
    let cjs_entry = r#""use strict";
const assert = require('assert');
assert.strictEqual((function() { return this; })(), undefined, 'strict mode must survive');
const electron = require('electron');
assert.strictEqual(require('electron'), electron, 'electron proxy identity must be stable');
assert.strictEqual(electron.app.name, 'Claude');
assert.strictEqual(electron.app.getVersion(), '1.2.3');
const { autoUpdater } = electron;
autoUpdater.setFeedURL({ url: 'https://updates.example.com' });
autoUpdater.checkForUpdates();
autoUpdater.quitAndInstall();
let seen = [];
const onErr = (err) => seen.push('err:' + err.message);
autoUpdater.on('error', onErr);
autoUpdater.once('checking-for-update', () => seen.push('checking'));
autoUpdater.emit('error', new Error('boom'));
autoUpdater.emit('checking-for-update');
autoUpdater.emit('checking-for-update');
autoUpdater.removeListener('error', onErr);
assert.strictEqual(autoUpdater.listenerCount('error'), 0);
assert.deepStrictEqual(seen, ['err:boom', 'checking']);

const electronMain = require('electron/main');
electronMain.autoUpdater.setFeedURL({ url: 'https://frozen.example.com' });
electronMain.autoUpdater.checkForUpdates();
electronMain.autoUpdater.quitAndInstall();
let frozenSeen = 0;
electronMain.autoUpdater.on('ping', () => { frozenSeen++; });
electronMain.autoUpdater.emit('ping');
assert.strictEqual(frozenSeen, 1);
assert.strictEqual(require('path').basename('/a/b'), 'b');
"#;
    let patched_cjs =
        injection::inject_autoupdate(cjs_entry, "claude", ModuleKind::CommonJs).unwrap();
    let cjs_path = dir.path().join("launcher.js");
    fs::write(&cjs_path, &patched_cjs).unwrap();

    let cjs_harness = dir.path().join("harness.cjs");
    fs::write(
        &cjs_harness,
        format!(
            r#"const assert = require('assert');
const Module = require('module');
const {{ EventEmitter }} = require('events');
let calls = 0;
class NativeAutoUpdater extends EventEmitter {{
  setFeedURL() {{ calls++; throw new Error('setFeedURL must be neutralized'); }}
  checkForUpdates() {{ calls++; throw new Error('checkForUpdates must be neutralized'); }}
  quitAndInstall() {{ calls++; throw new Error('quitAndInstall must be neutralized'); }}
}}
const au = new NativeAutoUpdater();
const fakeElectron = {{
  app: {{ name: 'Claude', getVersion: () => '1.2.3' }},
}};
Object.defineProperty(fakeElectron, 'autoUpdater', {{
  enumerable: true,
  configurable: true,
  get() {{ return au; }},
}});

const frozenEmitter = new EventEmitter();
const frozenAu = Object.freeze({{
  setFeedURL() {{ calls++; throw new Error('frozen setFeedURL must be neutralized'); }},
  checkForUpdates() {{ calls++; throw new Error('frozen checkForUpdates must be neutralized'); }},
  quitAndInstall() {{ calls++; throw new Error('frozen quitAndInstall must be neutralized'); }},
  on: (...a) => frozenEmitter.on(...a),
  emit: (...a) => frozenEmitter.emit(...a),
}});
const fakeElectronMain = {{ autoUpdater: frozenAu }};

const origLoad = Module._load;
Module._load = function(req, parent, isMain) {{
  if (req === 'electron') return fakeElectron;
  if (req === 'electron/main') return fakeElectronMain;
  return origLoad.apply(this, arguments);
}};
require({});
assert.strictEqual(calls, 0);
"#,
            serde_json::to_string(cjs_path.to_str().unwrap()).unwrap()
        ),
    )
    .unwrap();

    let output = Command::new("node").arg(&cjs_harness).output().unwrap();
    assert!(
        output.status.success(),
        "CJS shim test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    // 2. ESM execution test (verifies import hoisting, createRequire, singleton neutralization, and CJS hook)
    let esm_entry = r#""use strict";
import assert from 'assert';
import path from 'path';
globalThis.__mockAu.setFeedURL({ url: 'https://updates.example.com' });
globalThis.__mockAu.checkForUpdates();
globalThis.__mockAu.quitAndInstall();
let hits = 0;
globalThis.__mockAu.on('ok', () => { hits++; });
globalThis.__mockAu.emit('ok');
assert.strictEqual(hits, 1);
assert.strictEqual(globalThis.__mockCalls, 0);
assert.strictEqual(path.basename('/x/y'), 'y');
"#;
    let patched_esm = injection::inject_autoupdate(esm_entry, "demo", ModuleKind::Esm).unwrap();
    let esm_path = dir.path().join("main.mjs");
    fs::write(&esm_path, &patched_esm).unwrap();

    let esm_preload = dir.path().join("esm-preload.cjs");
    fs::write(
        &esm_preload,
        r#"const Module = require('module');
const { EventEmitter } = require('events');
globalThis.__mockCalls = 0;
class NativeAutoUpdater extends EventEmitter {
  setFeedURL() { globalThis.__mockCalls++; throw new Error('ESM setFeedURL must be neutralized'); }
  checkForUpdates() { globalThis.__mockCalls++; throw new Error('ESM checkForUpdates must be neutralized'); }
  quitAndInstall() { globalThis.__mockCalls++; throw new Error('ESM quitAndInstall must be neutralized'); }
}
const au = new NativeAutoUpdater();
globalThis.__mockAu = au;
const fakeElectron = { autoUpdater: au, app: { name: 'Demo' } };
const origLoad = Module._load;
Module._load = function(req, parent, isMain) {
  if (req === 'electron') return fakeElectron;
  return origLoad.apply(this, arguments);
};
"#,
    )
    .unwrap();

    let output = Command::new("node")
        .arg("--require")
        .arg(&esm_preload)
        .arg(&esm_path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "ESM shim test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
