use crate::{Result, invalid};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModuleKind {
    CommonJs,
    Esm,
}
fn validate_id(id: &str) -> Result<()> {
    // The marker is written inside a JavaScript block comment.
    if id.is_empty() || id.contains("*/") || id.chars().any(char::is_control) {
        return Err(invalid(
            "app ID must be nonempty without control characters or a comment end",
        ));
    }
    Ok(())
}
fn marker(id: &str) -> Result<String> {
    validate_id(id)?;
    Ok(format!("fonted-{id}-patch"))
}
fn autoupdate_marker(id: &str) -> Result<String> {
    validate_id(id)?;
    Ok(format!("fonted-{id}-autoupdate-patch"))
}
fn range(text: &str, id: &str) -> Result<Option<std::ops::Range<usize>>> {
    let marker = marker(id)?;
    let begin = format!("\n;/*{marker}*/(function(){{var __better_fonts_font=");
    let Some(start) = text.find(&begin) else {
        return existing(text, &marker).map(|value| value.map(|(range, _)| range));
    };
    let end_marker = format!("/*{marker}-end*/\n");
    let end = text[start..].find(&end_marker).ok_or_else(|| {
        invalid("incomplete better-fonts injection; refusing destructive removal")
    })? + start
        + end_marker.len();
    Ok(Some(start..end))
}
pub fn strip(text: &str, id: &str) -> Result<String> {
    let mut result = text.to_owned();
    while let Some(range) = range(&result, id)? {
        result.replace_range(range, "");
    }
    Ok(result)
}
pub fn detect(text: &str, id: &str) -> Result<Option<String>> {
    if let Some((_, font)) = existing(text, &marker(id)?)? {
        return Ok(Some(font));
    }
    let Some(r) = range(text, id)? else {
        return Ok(None);
    };
    let start = text[r.start..r.end]
        .find("var __better_fonts_font=")
        .unwrap()
        + r.start
        + "var __better_fonts_font=".len();
    let mut stream = serde_json::Deserializer::from_str(&text[start..r.end]).into_iter::<String>();
    Ok(Some(
        stream
            .next()
            .ok_or_else(|| invalid("missing injected font"))??,
    ))
}
// Read the actual persisted single-quoted JavaScript data emitted by the Go tool.
// Parse its quoted value before checking the exact suffix, so font contents cannot
// turn a marker-looking substring into a destructive removal boundary.
fn existing(text: &str, marker: &str) -> Result<Option<(std::ops::Range<usize>, String)>> {
    let begin = format!(
        "\n;/*{marker}*/(function(){{document.addEventListener(\"DOMContentLoaded\",function(){{var s=document.createElement(\"style\");s.textContent='"
    );
    let Some(start) = text.find(&begin) else {
        return Ok(None);
    };
    let value_start = start + begin.len();
    let mut characters = text[value_start..].char_indices();
    let mut css = String::new();
    while let Some((offset, character)) = characters.next() {
        match character {
            '\\' => match characters.next().map(|(_, c)| c) {
                Some('\'') => css.push('\''),
                Some('\\') => css.push('\\'),
                Some('n') => css.push('\n'),
                _ => return Err(invalid("invalid existing font injection escape")),
            },
            '\'' => {
                let end = value_start + offset;
                let suffix = "';document.head.appendChild(s)})})();\n";
                if !text[end..].starts_with(suffix) {
                    return Err(invalid("incomplete existing font injection"));
                }
                let font = css
                    .split_once(" { font-family: \"")
                    .and_then(|(_, rest)| rest.split_once("\", monospace !important; }"))
                    .map(|(font, _)| font.to_owned())
                    .ok_or_else(|| invalid("existing font injection has invalid CSS"))?;
                return Ok(Some((start..end + suffix.len(), font)));
            }
            character => css.push(character),
        }
    }
    Err(invalid("unterminated existing font injection"))
}
fn css_string(font: &str) -> String {
    let mut result = String::from("\"");
    for c in font.chars() {
        match c {
            '"' | '\\' => {
                result.push('\\');
                result.push(c);
            }
            c if c.is_control() => result.push_str(&format!("\\{:x} ", c as u32)),
            c => result.push(c),
        }
    }
    result.push('"');
    result
}
pub fn inject(text: &str, id: &str, font: &str) -> Result<String> {
    if font.trim().is_empty() || font.contains('\0') {
        return Err(invalid("font must be nonempty and contain no NUL"));
    }
    let marker = marker(id)?;
    let clean = strip(text, id)?;
    let css = format!(
        "*:not([data-cds*=\"Icon\"]):not([data-cds*=\"Icon\"] *):not([class*=\"icon\" i]):not([class*=\"Icon\"]):not([data-icon]):not(i):not(svg):not(svg *) {{ font-family: {}, monospace !important; }} [data-cds*=\"Icon\"], [data-cds*=\"Icon\"] * {{ font-family: var(--font-anthropicons, Anthropicons-Variable), sans-serif !important; }}",
        css_string(font)
    );
    Ok(format!(
        "{clean}\n;/*{marker}*/(function(){{var __better_fonts_font={};function apply(){{var s=document.createElement('style');s.textContent={};document.head.appendChild(s);}}if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',apply);else apply();}})();/*{marker}-end*/\n",
        serde_json::to_string(font)?,
        serde_json::to_string(&css)?
    ))
}

const AUTOUPDATE_CJS_START: &str = ";(function(){var __better_fonts_au=";
const AUTOUPDATE_ESM_START: &str = ";import { createRequire as __better_fonts_createRequire } from 'module';(function(){var __better_fonts_au=";
const AUTOUPDATE_PATCH_FN: &str = "function(u){if(!u||(typeof u!=='object'&&typeof u!=='function'))return u;var n=function(){};var ks=['setFeedURL','checkForUpdates','quitAndInstall'];for(var i=0;i<ks.length;i++){try{Object.defineProperty(u,ks[i],{value:n,configurable:true,writable:true});}catch(_){}}if(u.setFeedURL===n&&u.checkForUpdates===n&&u.quitAndInstall===n)return u;return new Proxy(Object.create(u),{get:function(_,p){if(p==='setFeedURL'||p==='checkForUpdates'||p==='quitAndInstall')return n;var v=Reflect.get(u,p,u);return typeof v==='function'?v.bind(u):v;}});};";
const AUTOUPDATE_HOOK_BODY: &str = "var M=r('module');if(M&&typeof M._load==='function'&&!M._load.__better_fonts_au){var orig=M._load,wrapped=new WeakMap(),auWrapped=new WeakMap(),patchAu=function(u){if(!u||(typeof u!=='object'&&typeof u!=='function'))return u;var w=auWrapped.get(u);if(!w){w=__better_fonts_au(u);auWrapped.set(u,w);}return w;},load=function(req){var mod=orig.apply(this,arguments);if((req==='electron'||req==='electron/main')&&mod&&typeof mod==='object'){var w=wrapped.get(mod);if(!w){w=new Proxy(mod,{get:function(t,p){var v=Reflect.get(t,p,t);if(p!=='autoUpdater')return v;var a=patchAu(v),d=Object.getOwnPropertyDescriptor(t,p);return d&&!d.configurable&&!d.writable&&!d.get&&a!==v?v:a;}});wrapped.set(mod,w);}return w;}return mod;};load.__better_fonts_au=true;M._load=load;}";

fn autoupdate_range(text: &str, id: &str) -> Result<Option<std::ops::Range<usize>>> {
    let marker = autoupdate_marker(id)?;
    let cjs_begin = format!("/*{marker}*/{AUTOUPDATE_CJS_START}");
    let esm_begin = format!("/*{marker}*/{AUTOUPDATE_ESM_START}");
    let start = match (text.find(&cjs_begin), text.find(&esm_begin)) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) | (None, Some(a)) => a,
        (None, None) => return Ok(None),
    };
    let end_marker = format!("/*{marker}-end*/\n");
    let end = text[start..].find(&end_marker).ok_or_else(|| {
        invalid("incomplete better-fonts autoupdate injection; refusing destructive removal")
    })? + start
        + end_marker.len();
    Ok(Some(start..end))
}

fn prologue_end(text: &str) -> usize {
    let mut pos = 0;
    if text.starts_with('\u{feff}') {
        pos += '\u{feff}'.len_utf8();
    }
    if text[pos..].starts_with("#!") {
        pos += text[pos..].find('\n').map_or(text.len() - pos, |nl| nl + 1);
    }
    let base = pos;
    let mut scan = base;
    loop {
        let rest = &text[scan..];
        let trimmed = rest.trim_start_matches([' ', '\t', '\r', '\n']);
        scan = text.len() - trimmed.len();
        let rest = &text[scan..];
        if rest.starts_with("//") {
            let Some(nl) = rest.find('\n') else {
                return base;
            };
            scan += nl + 1;
        } else if let Some(after_open) = rest.strip_prefix("/*") {
            let Some(end) = after_open.find("*/") else {
                return base;
            };
            scan += 2 + end + 2;
        } else {
            break;
        }
    }
    let rest = &text[scan..];
    if !rest.starts_with("\"use strict\"") && !rest.starts_with("'use strict'") {
        return base;
    }
    let after = &rest[12..];
    let after_ws = after.trim_start_matches([' ', '\t']);
    let mut end = scan + 12 + (after.len() - after_ws.len());
    let tail = &text[end..];
    if tail.starts_with(';') {
        end += 1;
        let tail = &text[end..];
        if tail.starts_with("\r\n") {
            end += 2;
        } else if tail.starts_with('\n') {
            end += 1;
        }
        end
    } else if tail.starts_with("\r\n") {
        end + 2
    } else if tail.starts_with('\n') {
        end + 1
    } else if tail.is_empty() {
        end
    } else {
        base
    }
}

pub fn has_autoupdate(text: &str, id: &str) -> Result<bool> {
    Ok(autoupdate_range(text, id)?.is_some())
}

pub fn strip_autoupdate(text: &str, id: &str) -> Result<String> {
    let mut result = text.to_owned();
    while let Some(range) = autoupdate_range(&result, id)? {
        result.replace_range(range, "");
    }
    Ok(result)
}

pub fn inject_autoupdate(text: &str, id: &str, kind: ModuleKind) -> Result<String> {
    let marker = autoupdate_marker(id)?;
    let clean = strip_autoupdate(text, id)?;
    let (prefix, require_expr, eager) = match kind {
        ModuleKind::CommonJs => (AUTOUPDATE_CJS_START, "require", ""),
        ModuleKind::Esm => (
            AUTOUPDATE_ESM_START,
            "__better_fonts_createRequire(import.meta.url)",
            "try{var e=r('electron');if(e&&e.autoUpdater)__better_fonts_au(e.autoUpdater);}catch(_){}",
        ),
    };
    let block = format!(
        "/*{marker}*/{prefix}{AUTOUPDATE_PATCH_FN}try{{var r={require_expr};{AUTOUPDATE_HOOK_BODY}{eager}}}catch(_){{}}}})();/*{marker}-end*/\n"
    );
    let at = prologue_end(&clean);
    Ok(format!("{}{block}{}", &clean[..at], &clean[at..]))
}
