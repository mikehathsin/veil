use std::path::PathBuf;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, VeilError>;

#[derive(Debug, Error)]
pub enum VeilError {
    #[error("Win32 error in {0}: {1}")]
    Win32(&'static str, #[source] windows::core::Error),

    #[error("Media Foundation error in {0}: {1}")]
    MediaFoundation(&'static str, #[source] windows::core::Error),

    #[error("D3D11/DXGI error in {0}: {1}")]
    D3D11(&'static str, #[source] windows::core::Error),

    #[error("Desktop wallpaper layer (Progman/WorkerW) not found")]
    DesktopLayerNotFound,

    #[error("Video file not found: {0}")]
    VideoNotFound(PathBuf),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
