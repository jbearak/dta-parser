use std::borrow::Cow;
use std::fmt;

/// Everything that can go wrong reading or writing a `.dta` file.
///
/// `offset` is the byte position in the file where a reader found the
/// problem, when there is one. `kind` says what sort of problem it is,
/// so a binding can tell a damaged file from one too large to read
/// without reading the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub offset: Option<u64>,
    pub message: String,
    pub kind: ErrorKind,
}

/// What sort of problem an [`Error`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The file is damaged or not a `.dta` file (the default).
    Corrupt,
    /// The file is fine, but a value or read does not fit in memory.
    TooLarge,
    /// The file or output could not be read or written, or the caller
    /// stopped the work.
    Io,
    /// The caller asked for something impossible: data that cannot be
    /// written, or an option that cannot hold.
    Invalid,
    /// The caller asked for a variable or rows the file does not have.
    OutOfRange,
    /// A bug: a thread panicked or could not start.
    Internal,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// A damaged-file error (kind `Corrupt`) with no position.
    pub fn new(message: impl Into<String>) -> Self {
        Error { offset: None, message: message.into(), kind: ErrorKind::Corrupt }
    }

    /// A damaged-file error (kind `Corrupt`) at byte `offset`.
    pub fn at(offset: u64, message: impl Into<String>) -> Self {
        Error { offset: Some(offset), message: message.into(), kind: ErrorKind::Corrupt }
    }

    /// An error in what the caller asked for (kind `Invalid`).
    pub fn invalid(message: impl Into<String>) -> Self {
        Error::new(message).of(ErrorKind::Invalid)
    }

    /// The same error, of kind `kind`.
    pub fn of(self, kind: ErrorKind) -> Self {
        Error { kind, ..self }
    }
}

/// Shown with control characters as escapes: a message can quote a
/// file's variable name, which then cannot drive a terminal.
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = printable(&self.message);
        match self.offset {
            Some(offset) => write!(f, "{message} (at byte {offset})"),
            None => f.write_str(&message),
        }
    }
}

/// `text` with its control characters (C0, DEL and C1) written as
/// `\u001b` and the like, so that printing it cannot move the cursor,
/// clear the screen or retitle a terminal. Other text is unchanged.
pub fn printable(text: &str) -> Cow<'_, str> {
    if !text.chars().any(char::is_control) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if c.is_control() {
            out.push_str(&format!("\\u{:04x}", c as u32));
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::new(e.to_string()).of(ErrorKind::Io)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_shows_control_characters_as_escapes() {
        let e = Error::at(3, "a\u{1b}[2J\u{9b}\u{7f} é");
        assert_eq!(e.to_string(), "a\\u001b[2J\\u009b\\u007f é (at byte 3)");
        assert!(matches!(printable("plain é"), Cow::Borrowed(_)));
    }
}
