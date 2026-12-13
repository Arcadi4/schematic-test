//! File-based harness for black-box schematic rendering tests.
//!
//! The library defines the on-disk contract and the prepare/collect workflow;
//! it never renders, launches a process or loads a plugin. A file consumer
//! reads `requests.json`, produces PNGs and `results.json`, and the collector
//! builds `manifest.json` and a human review queue.
//!
//! ```no_run
//! use schematic_test::{Run, Suite};
//!
//! # fn example() -> anyhow::Result<()> {
//! let suite = Suite::open("my-suite")?;
//! let run = suite.prepare("run-1")?;
//! println!("{} render requests", run.requests().len());
//!
//! // A file consumer now fills run-1/results.json and run-1/images/*.png.
//! let report = Run::open("run-1")?.collect()?;
//! # Ok(())
//! # }
//! ```

mod collect;
mod model;
mod run;
mod suite;

pub use model::{
    Camera, Expectation, Golden, Plan, Projection, RenderOptions, RenderRequest, RenderResult,
    Report, Requests, ResultSet, Status, TestCase, VERSION, View, Viewport,
};
pub use run::Run;
pub use suite::Suite;
