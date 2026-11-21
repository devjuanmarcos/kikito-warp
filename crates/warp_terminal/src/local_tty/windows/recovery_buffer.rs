use std::collections::VecDeque;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum AppendError {
    AllocationFailed,
    OffsetOverflow,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ReadError {
    FutureCursor,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct RecoveryRead {
    pub len: usize,
    pub next: u64,
    pub lost_bytes: u64,
}

pub(super) struct RecoveryBuffer {
    bytes: VecDeque<u8>,
    prefix: Vec<u8>,
    prefix_limit: usize,
    limit: usize,
    end: u64,
}

impl RecoveryBuffer {
    #[cfg(test)]
    pub fn new(limit: usize) -> Self {
        Self::with_prefix(limit, 0)
    }

    pub fn with_prefix(limit: usize, prefix_limit: usize) -> Self {
        Self {
            bytes: VecDeque::new(),
            prefix: Vec::new(),
            prefix_limit,
            limit,
            end: 0,
        }
    }

    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn append(&mut self, input: &[u8]) -> Result<(), AppendError> {
        let input_len = u64::try_from(input.len()).map_err(|_| AppendError::OffsetOverflow)?;
        let end = self.end.checked_add(input_len).ok_or(AppendError::OffsetOverflow)?;
        if self.prefix.len() as u64 == self.end {
            let prefix_len = input.len().min(self.prefix_limit.saturating_sub(self.prefix.len()));
            if self.prefix.try_reserve_exact(prefix_len).is_ok() {
                self.prefix.extend_from_slice(&input[..prefix_len]);
            }
        }
        let kept_input = &input[input.len().saturating_sub(self.limit)..];
        let keep_previous = self.limit.saturating_sub(kept_input.len()).min(self.bytes.len());
        let target_len = keep_previous + kept_input.len();

        if self
            .bytes
            .try_reserve_exact(target_len.saturating_sub(self.bytes.len()))
            .is_err()
        {
            self.retain_within_capacity(input, end);
            return Err(AppendError::AllocationFailed);
        }

        self.bytes.drain(..self.bytes.len() - keep_previous);
        self.bytes.extend(kept_input);
        self.end = end;
        Ok(())
    }

    fn retain_within_capacity(&mut self, input: &[u8], end: u64) {
        let capacity = self.bytes.capacity().min(self.limit);
        let kept_input = &input[input.len().saturating_sub(capacity)..];
        let keep_previous = capacity.saturating_sub(kept_input.len()).min(self.bytes.len());
        self.bytes.drain(..self.bytes.len() - keep_previous);
        self.bytes.extend(kept_input);
        self.end = end;
    }

    pub fn read_from(&self, cursor: u64, output: &mut [u8]) -> Result<RecoveryRead, ReadError> {
        if cursor > self.end {
            return Err(ReadError::FutureCursor);
        }

        if cursor < self.prefix.len() as u64 {
            let start = cursor as usize;
            let len = output.len().min(self.prefix.len() - start);
            output[..len].copy_from_slice(&self.prefix[start..start + len]);
            return Ok(RecoveryRead { len, next: cursor + len as u64, lost_bytes: 0 });
        }

        let start = self.end - self.bytes.len() as u64;
        let first = cursor.max(start);
        let skip = (first - start) as usize;
        let len = output.len().min(self.bytes.len() - skip);
        for (dst, src) in output.iter_mut().zip(self.bytes.iter().skip(skip)).take(len) {
            *dst = *src;
        }

        Ok(RecoveryRead {
            len,
            next: first + len as u64,
            lost_bytes: first - cursor,
        })
    }
}

#[cfg(test)]
#[path = "recovery_buffer_tests.rs"]
mod tests;
