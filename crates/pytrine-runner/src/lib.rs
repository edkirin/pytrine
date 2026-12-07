//! Running pytest: the process, the plugin protocol and the result model.

pub mod ansi;
pub mod history;
pub mod links;
pub mod model;
pub mod process;
pub mod protocol;
pub mod snapshot;
pub mod workers;

pub use ansi::{AnsiColor, AnsiStyle, OutputBuffer, StyledLine};
pub use history::{Comparison, History, RunRecord, RunSummary, compare};
pub use links::{SourceLink, find_links};
pub use model::{
    Counts, LeafResult, NodeKind, ResultNode, RunModel, RunState, StatusFilter, TestStatus,
    TreeSort, format_duration, format_duration_short,
};
pub use process::{RunHandle, RunMessage, RunRequest, start, start_command};
pub use protocol::{Event, Outcome, TestReport};
pub use snapshot::{ModelSnapshot, RunTabSnapshot, TabStore, TreeUiState};
pub use workers::Workers;
