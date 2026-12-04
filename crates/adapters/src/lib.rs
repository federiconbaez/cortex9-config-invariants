//! Adapters de los puertos de `cfginv-ports`.

pub mod config;
pub mod report;
pub mod rng;
pub mod solver;

pub use config::{FsConfigSource, MemConfigSource};
pub use report::{HumanReport, JsonReport};
pub use rng::SplitMix64;
pub use solver::{BruteForceSolver, GreedyBoxSolver};
