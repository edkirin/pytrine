//! Running pytest: the process, the plugin protocol and the result model.

pub mod ansi;
pub mod links;
pub mod model;
pub mod process;
pub mod protocol;
pub mod workers;

pub use ansi::{AnsiColor, AnsiStyle, OutputBuffer, StyledLine};
pub use links::{SourceLink, find_links};
pub use model::{
    Counts, LeafResult, NodeKind, ResultNode, RunModel, RunState, TestStatus, format_duration,
};
pub use process::{RunHandle, RunMessage, RunRequest, start, start_command};
pub use protocol::{Event, Outcome, TestReport};
pub use workers::Workers;
