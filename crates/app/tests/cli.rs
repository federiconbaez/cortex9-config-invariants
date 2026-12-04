//! Tests de integración del binario: salida, `--json` y códigos de salida.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_cx9-config-invariants"))
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run(args: &[&str]) -> Output {
    bin().args(args).current_dir(root()).output().unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn help_and_version() {
    let o = run(&["--help"]);
    assert_eq!(code(&o), 0);
    assert!(stdout(&o).contains("Códigos de salida"));
    assert_eq!(code(&run(&["--version"])), 0);
    assert_eq!(code(&run(&["nada"])), 2);
    assert_eq!(code(&run(&[])), 2);
}

#[test]
fn check_exit_codes() {
    let ok = run(&["check", "examples/cases/01-k8s-quota-v0/invariants.cx9"]);
    assert_eq!(code(&ok), 0, "{}", stdout(&ok));
    assert!(stdout(&ok).contains("[ok] proven"));
    let risk = run(&["check", "examples/cases/11-k8s-quota-v1/invariants.cx9"]);
    assert_eq!(code(&risk), 1);
    assert!(stdout(&risk).contains("[!!] at-risk"));
    let missing = run(&["check", "no-existe.cx9"]);
    assert_eq!(code(&missing), 2);
    assert!(String::from_utf8_lossy(&missing.stderr).contains("no-existe.cx9"));
}

#[test]
fn check_json() {
    let o = run(&[
        "check",
        "--json",
        "examples/cases/23-db-pool-v2/invariants.cx9",
    ]);
    assert_eq!(code(&o), 1);
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["summary"]["violated"], 1);
    assert_eq!(v["invariants"][0]["repair"]["kind"], "found");
}

#[test]
fn check_bad_rules_and_bad_config() {
    let d = std::env::temp_dir().join(format!("cfginv-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("r.cx9"), "file a = \"a.json\"\ninvariant p: a:x >\n").unwrap();
    let o = bin().args(["check"]).arg(d.join("r.cx9")).output().unwrap();
    assert_eq!(code(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("reglas:2:"));
    std::fs::write(
        d.join("s.cx9"),
        "file a = \"a.json\"\ninvariant p: a:x > 1\n",
    )
    .unwrap();
    let o = bin().args(["check"]).arg(d.join("s.cx9")).output().unwrap();
    assert_eq!(code(&o), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("no se pudo cargar 'a'"));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn demo_passes_and_detects_mismatches() {
    let o = run(&["demo", "--instances", "50"]);
    assert_eq!(code(&o), 0, "{}", stdout(&o));
    assert!(stdout(&o).contains("casos: 30/30 correctos"));
    let j = run(&["demo", "--instances", "20", "--json"]);
    assert_eq!(code(&j), 0);
    let v: serde_json::Value = serde_json::from_str(&stdout(&j)).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["cases"]["passed"], 30);

    let d = std::env::temp_dir().join(format!("cfginv-demo-{}", std::process::id()));
    let case = d.join("01");
    std::fs::create_dir_all(&case).unwrap();
    let src = root().join("examples/cases/11-k8s-quota-v1");
    for f in std::fs::read_dir(&src).unwrap() {
        let p = f.unwrap().path();
        std::fs::copy(&p, case.join(p.file_name().unwrap())).unwrap();
    }
    let exp = std::fs::read_to_string(case.join("expected.json")).unwrap();
    std::fs::write(case.join("expected.json"), exp.replace("at-risk", "proven")).unwrap();
    let o = bin()
        .args(["demo", "--instances", "5", "--cases"])
        .arg(&d)
        .output()
        .unwrap();
    assert_eq!(code(&o), 1);
    assert!(stdout(&o).contains("[!!] 01"));
    std::fs::remove_file(case.join("expected.json")).unwrap();
    let o = bin().args(["demo", "--cases"]).arg(&d).output().unwrap();
    assert_eq!(code(&o), 2);
    std::fs::remove_dir_all(&d).unwrap();
    assert_eq!(code(&run(&["demo", "--cases", "no-existe"])), 2);
}
