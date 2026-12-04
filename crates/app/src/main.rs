//! CLI `cx9-config-invariants`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cfginv_adapters::{
    BruteForceSolver, FsConfigSource, GreedyBoxSolver, HumanReport, JsonReport, SplitMix64,
};
use cfginv_app::check;
use cfginv_app::demo::{compare_solvers, run_case};
use cfginv_ports::Report;
use clap::{Parser, Subcommand};
use serde_json::json;

/// Verifica invariantes numéricas entre archivos YAML, TOML y JSON.
///
/// Cada invariante termina en un estado: proven (vale para todo el rango de
/// las `var`), holds (vale y no hay `var`), at-risk (vale hoy pero un valor
/// permitido la rompe; se muestra el más cercano) o violated (falla hoy; se
/// muestra la reparación mínima cuando se puede calcular).
///
/// Códigos de salida: 0 todo bien, 1 alguna invariante at-risk o violated
/// (o la demo no coincide), 2 error de uso, de reglas o de configuración.
#[derive(Parser, Debug)]
#[command(name = "cx9-config-invariants", version, about, long_about)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Analiza un archivo de reglas `.cx9`.
    Check {
        /// Archivo de reglas; las rutas de `file` son relativas a él.
        rules: PathBuf,
        /// Salida JSON en lugar de texto.
        #[arg(long)]
        json: bool,
    },
    /// Corre los casos de aceptación y la comparación de solvers con semilla fija.
    Demo {
        /// Directorio con un subdirectorio por caso (invariants.cx9 + expected.json).
        #[arg(long, default_value = "examples/cases")]
        cases: PathBuf,
        /// Semilla de las instancias aleatorias.
        #[arg(long, default_value_t = 519)]
        seed: u64,
        /// Cantidad de instancias aleatorias.
        #[arg(long, default_value_t = 500)]
        instances: usize,
        /// Salida JSON en lugar de texto.
        #[arg(long)]
        json: bool,
    },
}

fn run_check(rules: &Path, json_out: bool) -> ExitCode {
    let text = match fs::read_to_string(rules) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: {}: {e}", rules.display());
            return ExitCode::from(2);
        }
    };
    let base = rules.parent().unwrap_or_else(|| Path::new("."));
    match check(&text, base, &FsConfigSource, &GreedyBoxSolver) {
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
        Ok(outcomes) => {
            let name = rules.display().to_string();
            let out = if json_out {
                JsonReport.render(&name, &outcomes)
            } else {
                HumanReport.render(&name, &outcomes)
            };
            print!("{out}");
            if outcomes.iter().any(|o| o.status.is_failure()) {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
    }
}

fn run_demo(cases: &Path, seed: u64, instances: usize, json_out: bool) -> ExitCode {
    let mut dirs: Vec<PathBuf> = match fs::read_dir(cases) {
        Ok(rd) => rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect(),
        Err(e) => {
            eprintln!("error: {}: {e}", cases.display());
            return ExitCode::from(2);
        }
    };
    dirs.sort();
    let mut results = Vec::with_capacity(dirs.len());
    for d in &dirs {
        let name = d
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let (Ok(rules), Ok(expected)) = (
            fs::read_to_string(d.join("invariants.cx9")),
            fs::read_to_string(d.join("expected.json")),
        ) else {
            eprintln!(
                "error: {} no tiene invariants.cx9 y expected.json",
                d.display()
            );
            return ExitCode::from(2);
        };
        results.push(run_case(
            &name,
            &rules,
            &expected,
            d,
            &FsConfigSource,
            &GreedyBoxSolver,
        ));
    }
    let mut rng = SplitMix64::new(seed);
    let inst = compare_solvers(
        &mut rng,
        instances,
        &GreedyBoxSolver,
        &BruteForceSolver::default(),
    );
    let passed = results.iter().filter(|r| r.ok()).count();
    let checked: usize = results.iter().map(|r| r.invariants).sum();
    let ok = passed == results.len() && !results.is_empty() && inst.agree == inst.total;
    if json_out {
        let doc = json!({
            "cases": {"total": results.len(), "passed": passed, "invariants": checked,
                      "failures": results.iter().filter(|r| !r.ok()).map(|r| json!({"case": r.name, "mismatches": r.mismatches})).collect::<Vec<_>>()},
            "instances": {"seed": seed, "total": inst.total, "agree": inst.agree, "feasible": inst.feasible, "mismatches": inst.mismatches},
            "ok": ok,
        });
        println!("{}", serde_json::to_string_pretty(&doc).unwrap_or_default());
    } else {
        for r in &results {
            println!(
                "{} {} ({} invariantes)",
                if r.ok() { "[ok]" } else { "[!!]" },
                r.name,
                r.invariants
            );
            for m in &r.mismatches {
                println!("      {m}");
            }
        }
        println!(
            "casos: {passed}/{} correctos, {checked} invariantes comparadas",
            results.len()
        );
        println!(
            "instancias (semilla {seed}): {}/{} con el mismo costo que la fuerza bruta, {} con solución",
            inst.agree, inst.total, inst.feasible
        );
        for m in &inst.mismatches {
            println!("      {m}");
        }
        println!("aceptación: {}", if ok { "OK" } else { "FALLA" });
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let code = if e.use_stderr() { 2 } else { 0 };
            let _ = e.print();
            return ExitCode::from(code);
        }
    };
    match cli.cmd {
        Cmd::Check { rules, json } => run_check(&rules, json),
        Cmd::Demo {
            cases,
            seed,
            instances,
            json,
        } => run_demo(&cases, seed, instances, json),
    }
}
