//! Regla de dependencias: domain no depende de nada, ports solo de domain,
//! adapters de domain y ports, app de todo. Además, domain y ports no hacen
//! I/O ni usan reloj, entorno, procesos o azar.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Nombres en `[dependencies]` (no dev-dependencies).
fn deps(krate: &str) -> BTreeSet<String> {
    let text = fs::read_to_string(crates_dir().join(krate).join("Cargo.toml")).unwrap();
    let mut out = BTreeSet::new();
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == "[dependencies]";
            continue;
        }
        if inside {
            if let Some((name, _)) = t.split_once('=') {
                let n = name.trim();
                if !n.is_empty() && !n.starts_with('#') {
                    out.insert(n.to_string());
                }
            }
        }
    }
    out
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Código fuente sin los módulos `#[cfg(test)]` (los tests pueden usar más cosas).
fn production_source(krate: &str) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    rust_files(&crates_dir().join(krate).join("src"), &mut files);
    files
        .into_iter()
        .map(|p| {
            let text = fs::read_to_string(&p).unwrap();
            let prod = text.split("#[cfg(test)]").next().unwrap_or("").to_string();
            (p, prod)
        })
        .collect()
}

#[test]
fn domain_has_no_dependencies() {
    assert_eq!(deps("domain"), BTreeSet::new());
}

#[test]
fn ports_depend_only_on_domain() {
    assert_eq!(deps("ports"), set(&["cfginv-domain"]));
}

#[test]
fn adapters_do_not_depend_on_app() {
    let d = deps("adapters");
    assert!(d.contains("cfginv-domain") && d.contains("cfginv-ports"));
    assert!(
        !d.iter()
            .any(|x| x.contains("config-invariants") || x == "cfginv-app"),
        "{d:?}"
    );
}

#[test]
fn domain_and_ports_are_pure() {
    let forbidden = [
        "std::fs",
        "std::net",
        "std::io",
        "std::env",
        "std::process",
        "std::thread",
        "std::time",
        "SystemTime",
        "Instant",
        "rand::",
        "tokio",
    ];
    for krate in ["domain", "ports"] {
        for (path, src) in production_source(krate) {
            for f in forbidden {
                // ports puede nombrar rutas (std::path) pero no abrirlas.
                assert!(!src.contains(f), "{} usa {f}", path.display());
            }
        }
    }
}

#[test]
fn parser_of_this_test_sees_dependencies() {
    // Si el parser de Cargo.toml se rompiera, los tests de arriba pasarían en vacío.
    let app = deps("app");
    assert!(
        app.contains("cfginv-adapters") && app.contains("clap"),
        "{app:?}"
    );
}
