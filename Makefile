# Gates del repo. `make check` es lo mismo que corre el CI.
SHELL := /bin/bash
.DEFAULT_GOAL := help
MIN_EFFICACY ?= 98
SEED ?= 519

.PHONY: help hooks guards test-guards fmt lint test cover mutation demo cases install check

help: ## lista los objetivos
	@grep -E '^[a-z-]+:.*##' $(MAKEFILE_LIST) | sed 's/:.*## /\t/'

hooks: ## activa los hooks versionados en este clon
	scripts/install-hooks.sh

guards: ## gitleaks sobre la historia + grep de datos personales
	gitleaks git . --no-banner --redact -c .gitleaks.toml
	scripts/guard-pii.sh

test-guards: ## autotest de los guards
	scripts/test-guards.sh

fmt: ## formato
	cargo fmt --all -- --check

lint: fmt ## clippy pedantic con -D warnings
	cargo clippy --workspace --all-targets -- -D warnings

test: ## todos los tests (incluye reglas de capas y propiedades)
	cargo test --workspace

cover: ## cobertura de líneas (cargo-llvm-cov)
	cargo llvm-cov --workspace --summary-only --fail-under-lines 95

mutation: ## cargo-mutants sobre el dominio, falla bajo MIN_EFFICACY
	MIN_EFFICACY=$(MIN_EFFICACY) scripts/mutation.sh

demo: ## 30 casos de aceptación + 500 instancias con semilla fija
	cargo run --release -q -p cx9-config-invariants -- demo --seed $(SEED)

cases: ## regenera examples/cases con el oráculo en Python
	python3 scripts/gen_cases.py --seed $(SEED)

install: ## instala el binario desde este clon
	cargo install --path crates/app --locked

check: guards test-guards lint test demo ## todo lo que gatea el CI (sin mutación)
