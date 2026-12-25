/// Messages are shown to the user, so each says what to do next where there is something to do.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("{tool} is missing. {fix}")]
    MissingTool { tool: &'static str, fix: String },
    #[error("The site is limiting downloads. Wait a few minutes, then try again.")]
    RateLimited,
    #[error("Couldn't connect. Check your internet connection. ({0})")]
    Network(String),
    #[error("{0}")]
    Source(String),
    #[error("{0}")]
    Input(String),
    #[error("Couldn't use {path}: {reason}")]
    File { path: String, reason: String },
    #[error("Couldn't read the saved downloads: {0}")]
    Database(String),
    #[error("The {0} download didn't match its checksum, so it was deleted")]
    Checksum(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn file(path: &std::path::Path, reason: impl ToString) -> Self {
        Self::File {
            path: path.display().to_string(),
            reason: reason.to_string(),
        }
    }

    /// Whether trying again without changing anything could work.
    pub fn is_temporary(&self) -> bool {
        matches!(self, Self::RateLimited | Self::Network(_))
    }
}
