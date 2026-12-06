// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#[cfg(not(feature = "std"))]
use core::result;

/// `IoError` is the error type used by all Symphonia I/O readers and streams
#[cfg(feature = "std")]
pub type IoError = std::io::Error;

/// `IoResult<T>`, convenience type alias for `Result<T, IoError>`
#[cfg(feature = "std")]
pub type IoResult<T> = std::io::Result<T>;

/// `IoResult<T>`, convenience type alias for `Result<T, IoError>`
#[cfg(not(feature = "std"))]
pub type IoResult<T> = result::Result<T, IoError>;

/// `IoErrorKind` classifies a [`IoError`] in builds without the standard library.
///
/// The kind is the only part of an error that the reading stack or its consumers depend on for
/// control flow, so it must be retained when an error crosses the I/O boundary.
#[cfg(not(feature = "std"))]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoErrorKind {
    /// The stream was exhausted. The read extended past the end of the source, or past the bound of
    /// a scoped stream.
    Eof,
    /// The I/O operation was interrupted and may be retried.
    Interrupted,
    /// The end of a read-ahead buffer or bitstream was reached.
    EndOfBitstream,
    /// A generic I/O error with a static message.
    Message(&'static str),
}

#[cfg(not(feature = "std"))]
impl IoErrorKind {
    fn as_str(&self) -> &'static str {
        match self {
            IoErrorKind::Eof => "unexpected end of stream",
            IoErrorKind::Interrupted => "I/O operation interrupted",
            IoErrorKind::EndOfBitstream => "unexpected end of bitstream",
            IoErrorKind::Message(msg) => msg,
        }
    }
}

/// `IoError` is the error type used by all Symphonia I/O readers and streams.
///
/// This is a lightweight equivalent of [`std::io::Error`] for builds without the standard library
#[cfg(not(feature = "std"))]
#[derive(Debug)]
pub struct IoError {
    kind: IoErrorKind,
    message: Option<&'static str>,
}

#[cfg(not(feature = "std"))]
impl IoError {
    const fn new(kind: IoErrorKind, message: Option<&'static str>) -> Self {
        IoError { kind, message }
    }

    pub(crate) const fn eof() -> Self {
        IoError::new(IoErrorKind::Eof, None)
    }

    pub(crate) const fn eof_message(message: &'static str) -> Self {
        IoError::new(IoErrorKind::Eof, Some(message))
    }

    pub(crate) const fn end_of_bitstream() -> Self {
        IoError::new(IoErrorKind::EndOfBitstream, None)
    }

    pub(crate) const fn message(msg: &'static str) -> Self {
        IoError::new(IoErrorKind::Message(msg), None)
    }

    pub(crate) const fn interrupted() -> Self {
        IoError::new(IoErrorKind::Interrupted, None)
    }

    /// Returns the kind of this error.
    pub fn kind(&self) -> IoErrorKind {
        self.kind
    }

    /// Returns the static message of this error, if one was provided.
    pub fn as_message(&self) -> Option<&'static str> {
        self.message
    }
}

#[cfg(not(feature = "std"))]
impl core::fmt::Display for IoError {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self.message {
            Some(msg) => f.write_str(msg),
            None => f.write_str(self.kind.as_str()),
        }
    }
}

#[cfg(not(feature = "std"))]
impl core::error::Error for IoError {}

/// Creates an error showing the stream was exhausted
pub fn eof_error() -> IoError {
    #[cfg(feature = "std")]
    {
        IoError::from(std::io::ErrorKind::UnexpectedEof)
    }
    #[cfg(not(feature = "std"))]
    {
        IoError::eof()
    }
}

/// Creates an error showing the stream was exhausted, with an additional static message
/// describing the boundary that was exceeded
pub(crate) fn eof_error_with_message(message: &'static str) -> IoError {
    #[cfg(feature = "std")]
    {
        IoError::new(std::io::ErrorKind::UnexpectedEof, message)
    }
    #[cfg(not(feature = "std"))]
    {
        IoError::eof_message(message)
    }
}

/// Creates an error showing the end of a read-ahead buffer or bitstream was reached
pub fn end_of_bitstream_error() -> IoError {
    #[cfg(feature = "std")]
    {
        IoError::other("unexpected end of bitstream")
    }
    #[cfg(not(feature = "std"))]
    {
        IoError::end_of_bitstream()
    }
}

/// Creates a generic I/O error with the given static message
pub fn message_error(message: &'static str) -> IoError {
    #[cfg(feature = "std")]
    {
        IoError::other(message)
    }
    #[cfg(not(feature = "std"))]
    {
        IoError::message(message)
    }
}

/// Creates an error showing the I/O operation was interrupted and may be retried
pub fn interrupted_error() -> IoError {
    #[cfg(feature = "std")]
    {
        IoError::from(std::io::ErrorKind::Interrupted)
    }
    #[cfg(not(feature = "std"))]
    {
        IoError::interrupted()
    }
}

/// Returns `true` if the error says the stream was exhausted
pub fn is_eof(err: &IoError) -> bool {
    #[cfg(feature = "std")]
    {
        err.kind() == std::io::ErrorKind::UnexpectedEof
    }
    #[cfg(not(feature = "std"))]
    {
        err.kind() == IoErrorKind::Eof
    }
}

/// Returns `true` if the error says the end of a read-ahead buffer or bitstream was reached.
pub fn is_end_of_bitstream(err: &IoError) -> bool {
    #[cfg(feature = "std")]
    {
        err.kind() == std::io::ErrorKind::Other
    }
    #[cfg(not(feature = "std"))]
    {
        err.kind() == IoErrorKind::EndOfBitstream
    }
}

/// Returns `true` if the error is an unclassified "other" I/O error
///
/// Errors created by [`message_error`] and [`end_of_bitstream_error`] are classified as this
pub fn is_other_error(err: &IoError) -> bool {
    #[cfg(feature = "std")]
    {
        err.kind() == std::io::ErrorKind::Other
    }
    #[cfg(not(feature = "std"))]
    {
        matches!(err.kind(), IoErrorKind::Message(_) | IoErrorKind::EndOfBitstream)
    }
}

/// Returns `true` if the error says the I/O operation was interrupted and may be retried
pub fn is_interrupted(err: &IoError) -> bool {
    #[cfg(feature = "std")]
    {
        err.kind() == std::io::ErrorKind::Interrupted
    }
    #[cfg(not(feature = "std"))]
    {
        err.kind() == IoErrorKind::Interrupted
    }
}
