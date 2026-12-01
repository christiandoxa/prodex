use crate::MojoError::{self, Capacity};

/// Writes original JSON fragments within the operation's output byte limit.
pub(super) struct JsonOutput {
    bytes: Vec<u8>,
    capacity: usize,
}

impl JsonOutput {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            bytes: Vec::new(),
            capacity,
        }
    }

    pub(super) fn position(&self) -> usize {
        self.bytes.len()
    }

    pub(super) fn truncate(&mut self, position: usize) {
        self.bytes.truncate(position);
    }

    pub(super) fn append(&mut self, value: &[u8]) -> Result<(), MojoError> {
        if value.len() > self.capacity - self.bytes.len() {
            return Err(Capacity);
        }
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    pub(super) fn separator(&mut self, start: usize) -> Result<(), MojoError> {
        if self.bytes.len() != start {
            self.append(b",")?;
        }
        Ok(())
    }

    pub(super) fn field(&mut self, start: usize, key: &[u8]) -> Result<(), MojoError> {
        self.separator(start)?;
        self.append(key)
    }

    pub(super) fn finish(self, write: Result<(), MojoError>) -> Result<Vec<u8>, MojoError> {
        match write {
            Ok(()) => Ok(self.bytes),
            Err(_) if self.bytes.len() == self.capacity => Err(Capacity),
            Err(error) => Err(error),
        }
    }
}
