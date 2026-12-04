//! Suite de contrato del puerto `ConfigSource`: todos los adapters la pasan.

use std::path::{Path, PathBuf};

use cfginv_adapters::{config::parse_json, FsConfigSource, MemConfigSource};
use cfginv_domain::Value;
use cfginv_ports::ConfigSource;

const SAMPLE_JSON: &str = r#"{"spec":{"replicas":3,"memory":"512Mi","ratio":0.75,
  "ports":[{"name":"http","port":8080}],"enabled":true}}"#;
const SAMPLE_YAML: &str = "spec:\n  replicas: 3\n  memory: 512Mi\n  ratio: 0.75\n  ports:\n    - name: http\n      port: 8080\n  enabled: true\n";
const SAMPLE_TOML: &str = "[spec]\nreplicas = 3\nmemory = \"512Mi\"\nratio = 0.75\nenabled = true\n[[spec.ports]]\nname = \"http\"\nport = 8080\n";

fn expected() -> Value {
    parse_json(SAMPLE_JSON).unwrap()
}

/// El contrato: el archivo de ejemplo se lee como `expected()` y uno que no
/// existe da un error que nombra la ruta.
fn contract(src: &dyn ConfigSource, sample: &Path, missing: &Path) {
    assert_eq!(
        src.load(sample).unwrap(),
        expected(),
        "{}",
        sample.display()
    );
    let e = src.load(missing).unwrap_err();
    assert_eq!(e.path, missing.display().to_string());
    assert_ne!(e.msg, "");
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("cfginv-contract-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn fs_source_yaml_toml_json() {
    let d = tmpdir("fs");
    for (name, body) in [
        ("s.yaml", SAMPLE_YAML),
        ("s.yml", SAMPLE_YAML),
        ("s.toml", SAMPLE_TOML),
        ("s.json", SAMPLE_JSON),
    ] {
        std::fs::write(d.join(name), body).unwrap();
        contract(
            &FsConfigSource,
            &d.join(name),
            &d.join(format!("no-{name}")),
        );
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn fs_source_rejects_unknown_extension_and_bad_syntax() {
    let d = tmpdir("bad");
    std::fs::write(d.join("x.ini"), "a=1").unwrap();
    let e = FsConfigSource.load(&d.join("x.ini")).unwrap_err();
    assert!(e.msg.contains("extensión no soportada"), "{}", e.msg);
    std::fs::write(d.join("x.json"), "{").unwrap();
    assert!(FsConfigSource.load(&d.join("x.json")).is_err());
    std::fs::write(d.join("X.YAML"), "a: 1").unwrap();
    assert!(FsConfigSource.load(&d.join("X.YAML")).is_ok());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn mem_source() {
    let mut m = MemConfigSource::default();
    m.insert("sample.yaml", expected());
    contract(&m, Path::new("sample.yaml"), Path::new("missing.yaml"));
}
