use crate::KernelError::{self, Capacity};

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

    pub(crate) fn truncate(&mut self, position: usize) {
        self.bytes.truncate(position);
    }

    pub(crate) fn written_from(&self, position: usize) -> &[u8] {
        &self.bytes[position..]
    }

    pub(crate) fn append(&mut self, value: &[u8]) -> Result<(), KernelError> {
        if value.len() > self.capacity - self.bytes.len() {
            return Err(Capacity);
        }
        self.bytes.try_reserve(value.len()).map_err(|_| Capacity)?;
        self.bytes.extend_from_slice(value);
        Ok(())
    }

    pub(crate) fn escaped(&mut self, value: &str) -> Result<(), KernelError> {
        super::write_escaped_json_string(self, value).map_err(|_| Capacity)
    }

    pub(crate) fn quoted(&mut self, value: &str) -> Result<(), KernelError> {
        self.append(b"\"")?;
        self.escaped(value)?;
        self.append(b"\"")
    }

    pub(crate) fn unsigned(&mut self, mut value: u64) -> Result<(), KernelError> {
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

    pub(crate) fn separator(&mut self, start: usize) -> Result<(), KernelError> {
        if self.bytes.len() != start {
            self.append(b",")?;
        }
        Ok(())
    }

    pub(crate) fn field(&mut self, start: usize, key: &[u8]) -> Result<(), KernelError> {
        self.separator(start)?;
        self.append(key)
    }

    pub(crate) fn raw_field(
        &mut self,
        start: usize,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), KernelError> {
        self.field(start, key)?;
        self.append(value)
    }

    pub(crate) fn finish(self, write: Result<(), KernelError>) -> Result<Vec<u8>, KernelError> {
        match write {
            Ok(()) => Ok(self.bytes),
            Err(_) if self.bytes.len() == self.capacity => Err(Capacity),
            Err(error) => Err(error),
        }
    }
}

impl std::fmt::Write for JsonOutput {
    fn write_str(&mut self, value: &str) -> std::fmt::Result {
        self.append(value.as_bytes()).map_err(|_| std::fmt::Error)
    }
}
