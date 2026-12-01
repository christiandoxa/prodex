use crate::MojoError::{self, Capacity};

/// Writes original JSON fragments within the operation's output byte limit.
pub(crate) struct JsonOutput {
    bytes: Vec<u8>,
    capacity: usize,
}

impl JsonOutput {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            bytes: Vec::new(),
            capacity,
        }
    }

    pub(crate) fn position(&self) -> usize {
        self.bytes.len()
    }

    #[cfg(feature = "mojo-provider-constraints")]
    pub(crate) fn truncate(&mut self, position: usize) {
        self.bytes.truncate(position);
    }

    #[cfg(feature = "mojo-provider-constraints")]
    pub(crate) fn written_from(&self, position: usize) -> &[u8] {
        &self.bytes[position..]
    }

    pub(crate) fn append(&mut self, value: &[u8]) -> Result<(), MojoError> {
        if value.len() > self.capacity - self.bytes.len() {
            return Err(Capacity);
        }
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    pub(crate) fn separator(&mut self, start: usize) -> Result<(), MojoError> {
        if self.bytes.len() != start {
            self.append(b",")?;
        }
        Ok(())
    }

    #[cfg(feature = "mojo-provider-constraints")]
    pub(crate) fn field(&mut self, start: usize, key: &[u8]) -> Result<(), MojoError> {
        self.separator(start)?;
        self.append(key)
    }

    #[cfg(feature = "mojo-provider-constraints")]
    pub(crate) fn raw_field(
        &mut self,
        start: usize,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), MojoError> {
        self.field(start, key)?;
        self.append(value)
    }

    pub(crate) fn finish(self, write: Result<(), MojoError>) -> Result<Vec<u8>, MojoError> {
        match write {
            Ok(()) => Ok(self.bytes),
            Err(_) if self.bytes.len() == self.capacity => Err(Capacity),
            Err(error) => Err(error),
        }
    }
}
