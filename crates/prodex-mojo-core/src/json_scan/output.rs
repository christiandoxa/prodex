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

    #[cfg(any(feature = "mojo-rich", feature = "mojo-provider-constraints"))]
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
        self.bytes.try_reserve(value.len()).map_err(|_| Capacity)?;
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    #[cfg(feature = "mojo-runtime")]
    pub(crate) fn escaped(&mut self, value: &str) -> Result<(), MojoError> {
        super::write_escaped_json_string(self, value).map_err(|_| Capacity)
    }

    #[cfg(feature = "mojo-runtime")]
    pub(crate) fn quoted(&mut self, value: &str) -> Result<(), MojoError> {
        self.append(b"\"")?;
        self.escaped(value)?;
        self.append(b"\"")
    }

    #[cfg(feature = "mojo-rich")]
    pub(crate) fn unsigned(&mut self, mut value: u64) -> Result<(), MojoError> {
        let mut decimal = [0; 20];
        let mut start = decimal.len();
        loop {
            start -= 1;
            decimal[start] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                return self.append(&decimal[start..]);
            }
        }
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

#[cfg(feature = "mojo-runtime")]
impl std::fmt::Write for JsonOutput {
    fn write_str(&mut self, value: &str) -> std::fmt::Result {
        self.append(value.as_bytes()).map_err(|_| std::fmt::Error)
    }
}
