use time::OffsetDateTime;

/// Source of the current time, injected so tests can control timestamps.
pub trait Clock: Send + Sync {
    fn now(&self) -> OffsetDateTime;
}

/// Production clock backed by the operating system.
///
/// Truncates to microseconds so in-memory timestamps match PostgreSQL
/// `timestamptz` precision after a round trip.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();
        let micros = now.unix_timestamp_nanos() / 1_000;
        OffsetDateTime::from_unix_timestamp_nanos(micros * 1_000).unwrap_or(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_truncates_to_postgres_precision() {
        assert_eq!(SystemClock.now().unix_timestamp_nanos() % 1_000, 0);
    }
}
