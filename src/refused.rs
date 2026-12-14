//! An item a set would not take, handed back with the reason.

use crate::Error;

/// An item a set refused, returned with the [`Error`](enum@crate::Error) saying why, so it can
/// be fixed and tried again.
///
/// `?` in a function returning [`crate::Result`] keeps the reason and drops
/// the item.
#[derive(Debug)]
pub struct Refused<T> {
    /// Boxed to keep `Result`s small.
    value: Box<T>,
    reason: Error,
}

impl<T> Refused<T> {
    pub(crate) fn new(value: T, reason: Error) -> Self {
        Self {
            value: Box::new(value),
            reason,
        }
    }

    /// Why the item was refused.
    pub fn reason(&self) -> &Error {
        &self.reason
    }

    /// The refused item.
    pub fn into_value(self) -> T {
        *self.value
    }
}

impl<T> std::fmt::Display for Refused<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "refused: {}", self.reason)
    }
}

impl<T: std::fmt::Debug> std::error::Error for Refused<T> {}

/// Keeps the reason and drops the item.
impl<T> From<Refused<T>> for Error {
    fn from(refused: Refused<T>) -> Self {
        refused.reason
    }
}
