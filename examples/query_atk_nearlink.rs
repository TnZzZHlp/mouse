//! Exact official EVISION `power_info` request for ATK X1 `NearLink` 8K.
//! No arbitrary command input, configuration writes or upgrade interface.
use anyhow::{Context, Result};
use hidapi::HidApi;
use mouse::devices::{
    atk::x1_nearlink_8k,
    protocols::evision::{self, Response},
};
use std::time::{Duration, Instant};

fn main() -> Result<()> {
    let pid = std::env::args().nth(1).map_or(Ok(0x108c), |value| {
        u16::from_str_radix(value.trim_start_matches("0x"), 16)
    })?;
    anyhow::ensure!(
        matches!(pid, 0x108b | 0x108c),
        "Only ATK X1 NearLink 8K wired (108B) or 8K dongle (108C) PIDs allowed"
    );
    let (report_id, usage_page) = if pid == 0x108b {
        (evision::WIRED_REPORT_ID, 0xffb0)
    } else {
        (evision::WIRELESS_REPORT_ID, 0xffb3)
    };
    let api = HidApi::new()?;
    let info = api
        .device_list()
        .find(|info| {
            info.vendor_id() == 0x373b
                && info.product_id() == pid
                && info.usage_page() == usage_page
                && info.usage() == 1
        })
        .with_context(|| {
            format!("ATK X1 NearLink 8K {usage_page:04X}:0001 collection not connected")
        })?;
    let device = info.open_device(&api)?;
    let request_code = evision::next_request_code(0);
    let request = evision::battery_request(report_id, request_code)
        .context("Failed to build EVISION power_info request")?;
    println!("GET POWER_INFO (report_id={report_id}) {request:02X?}");
    let written = device.write(&request)?;
    anyhow::ensure!(
        written == request.len(),
        "Incomplete GET request: {written}"
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        let timeout_ms = i32::try_from(remaining.as_millis().clamp(1, 100)).unwrap_or(100);
        let mut report = [0; evision::REPORT_LEN];
        let size = device.read_timeout(&mut report, timeout_ms)?;
        if size != 0 {
            println!("RESPONSE size={size} {:02X?}", &report[..size]);
            match evision::classify_response(&report[..size], report_id, request_code) {
                Response::Data(_) => {
                    let battery = x1_nearlink_8k::decode(&report[..size])
                        .context("EVISION power_info returned invalid battery payload")?;
                    println!(
                        "battery={}% charging={:?} raw_charging={} cmd_byte={:02X}",
                        battery.percent, battery.charging, battery.raw_charging, report[3]
                    );
                    return Ok(());
                }
                Response::Disconnected => {
                    anyhow::bail!("EVISION device reported disconnected (all-zero payload)");
                }
                Response::DeviceError(code) => {
                    anyhow::bail!("EVISION power_info returned error status 0x{code:02X}");
                }
                Response::Unrelated => {}
            }
        }
    }
    anyhow::bail!("No EVISION power_info response within 3 seconds")
}
