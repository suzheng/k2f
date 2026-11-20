use k2f_core::NodeEditError;
use std::fmt;

#[derive(Debug)]
pub enum EditError {
    Node(NodeEditError),
    Validation(String),
    Layout(String),
    Package(String),
    NoCaret,
    EmptyHistory,
    /// The tree was not changed. The message is for the status bar.
    Rejected(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Node(err) => write!(f, "{err}"),
            Self::Validation(msg) | Self::Layout(msg) | Self::Package(msg) => f.write_str(msg),
            Self::NoCaret => f.write_str("no caret"),
            Self::EmptyHistory => f.write_str("empty edit history"),
            Self::Rejected(msg) => f.write_str(msg),
        }
    }
}

impl From<NodeEditError> for EditError {
    fn from(err: NodeEditError) -> Self {
        Self::Node(err)
    }
}

pub(crate) fn validation(err: impl fmt::Display) -> EditError {
    EditError::Validation(format!("Content validation error: {err}"))
}
