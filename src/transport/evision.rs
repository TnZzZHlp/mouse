//! Read-only EVISION `power_info` battery query transport.
//! Configuration, keymap, pairing and firmware commands are not implemented.
use crate::{
    devices::{
        MouseDriver,
        protocols::evision::{self, Response},
    },
    diagnostics::log,
    model::{Battery, DeviceIdentity, ReportKind},
    transport::BatteryConnection,
};
use anyhow::Result;
use hidapi::HidDevice;
use std::{
    sync::atomic::{AtomicU16, Ordering},
    time::{Duration, Instant},
};

const QUERY_INTERVAL: Duration = Duration::from_secs(15);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_READ_SLICE_MS: u128 = 1000;

/// Shared across reconnects so a newly opened handle does not immediately reuse `1`.
static REQUEST_COUNTER: AtomicU16 = AtomicU16::new(0);

fn allocate_request_code() -> u16 {
    let mut current = REQUEST_COUNTER.load(Ordering::Relaxed);
    loop {
        let next = evision::next_request_code(current);
        match REQUEST_COUNTER.compare_exchange_weak(
            current,
            next,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return next,
            Err(observed) => current = observed,
        }
    }
}

fn read_timeout_ms(deadline: Option<Instant>, now: Instant) -> Option<i32> {
    match deadline {
        None => Some(1000),
        Some(limit) => {
            let remaining = limit.checked_duration_since(now)?;
            let millis = remaining.as_millis().clamp(1, MAX_READ_SLICE_MS);
            i32::try_from(millis).ok()
        }
    }
}

pub struct EvisionConnection {
    device: HidDevice,
    identity: DeviceIdentity,
    driver: &'static dyn MouseDriver,
    report_id: u8,
    pending_request: Option<u16>,
    next_query: Instant,
    deadline: Option<Instant>,
    logged_report: bool,
}

impl EvisionConnection {
    pub fn new(
        device: HidDevice,
        identity: DeviceIdentity,
        driver: &'static dyn MouseDriver,
        report_id: u8,
    ) -> Self {
        Self {
            device,
            identity,
            driver,
            report_id,
            pending_request: None,
            next_query: Instant::now(),
            deadline: None,
            logged_report: false,
        }
    }
}

impl BatteryConnection for EvisionConnection {
    fn identity(&self) -> &DeviceIdentity {
        &self.identity
    }
    fn report_kind(&self) -> ReportKind {
        ReportKind::QueryResponse
    }
    fn read(&mut self) -> Result<Option<Battery>> {
        let now = Instant::now();
        if self.deadline.is_none() && now >= self.next_query {
            let code = allocate_request_code();
            let request = evision::battery_request(self.report_id, code)
                .ok_or_else(|| anyhow::anyhow!("Invalid EVISION report_id {}", self.report_id))?;
            let written = self.device.write(&request)?;
            anyhow::ensure!(
                written == request.len(),
                "Incomplete EVISION power_info GET request"
            );
            let sent_at = Instant::now();
            self.pending_request = Some(code);
            self.next_query = sent_at + QUERY_INTERVAL;
            self.deadline = Some(sent_at + RESPONSE_TIMEOUT);
        }
        let Some(timeout_ms) = read_timeout_ms(self.deadline, Instant::now()) else {
            self.deadline = None;
            self.pending_request = None;
            anyhow::bail!("EVISION power_info response timed out");
        };
        let mut report = [0; evision::REPORT_LEN];
        let size = self.device.read_timeout(&mut report, timeout_ms)?;
        let Some(expected_code) = self.pending_request else {
            return Ok(None);
        };
        match evision::classify_response(&report[..size], self.report_id, expected_code) {
            Response::Data(_) => {
                self.deadline = None;
                self.pending_request = None;
                let battery = self.driver.decode(&report[..size]).ok_or_else(|| {
                    anyhow::anyhow!(
                        "EVISION power_info returned invalid battery payload: {:02X?}",
                        &report[..size]
                    )
                })?;
                if !self.logged_report {
                    log(&format!(
                        "EVISION battery response: {:02X?}",
                        &report[..size]
                    ));
                    self.logged_report = true;
                }
                Ok(Some(battery))
            }
            Response::Disconnected => {
                self.deadline = None;
                self.pending_request = None;
                anyhow::bail!("EVISION device reported disconnected (all-zero payload)");
            }
            Response::DeviceError(code) => {
                self.deadline = None;
                self.pending_request = None;
                anyhow::bail!("EVISION power_info returned error status 0x{code:02X}");
            }
            Response::Unrelated => {
                if self
                    .deadline
                    .is_some_and(|deadline| Instant::now() >= deadline)
                {
                    self.deadline = None;
                    self.pending_request = None;
                    anyhow::bail!("EVISION power_info response timed out");
                }
                Ok(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocate_request_code_advances_and_never_returns_reserved() {
        let first = allocate_request_code();
        let second = allocate_request_code();
        assert!(!evision::is_reserved_request_code(first));
        assert!(!evision::is_reserved_request_code(second));
        assert_ne!(first, second);
    }

    #[test]
    fn read_timeout_clamps_to_remaining_deadline_and_expires() {
        let base = Instant::now();
        assert_eq!(read_timeout_ms(None, base), Some(1000));
        assert_eq!(
            read_timeout_ms(Some(base + Duration::from_secs(3)), base),
            Some(1000)
        );
        assert_eq!(
            read_timeout_ms(Some(base + Duration::from_millis(350)), base),
            Some(350)
        );
        assert_eq!(read_timeout_ms(Some(base), base), Some(1));
        assert_eq!(
            read_timeout_ms(Some(base), base + Duration::from_millis(1)),
            None
        );
    }
}
