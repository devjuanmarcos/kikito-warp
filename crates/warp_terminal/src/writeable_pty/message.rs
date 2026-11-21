use std::borrow::Cow;

use crate::SizeInfo;

/// Messages that may be sent to the `EventLoop`.
#[derive(Debug)]
pub enum Message {
    /// Data that should be written to the PTY.
    Input(Cow<'static, [u8]>),

    /// Indicates that the `EventLoop` should be shut down.
    Shutdown,

    /// Indicates that the child process has exited.
    ///
    /// Only used on Windows, as we need to pass this information to the
    /// event loop via the channel (and cannot use the child event token).
    #[cfg_attr(not(windows), allow(dead_code))]
    ChildExited,

    /// Indicates that a recoverable terminal connection was lost.
    #[cfg(windows)]
    PtyDisconnected,

    /// Output was discarded while a recoverable terminal was disconnected.
    #[cfg(windows)]
    RecoveryOutputLost(u64),

    /// Instruction to resize the PTY.
    Resize(SizeInfo),
}
