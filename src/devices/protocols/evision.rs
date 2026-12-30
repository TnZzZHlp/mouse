//! Validated payloads for the 64-byte EVISION Report 4 / Report 5 format.
//!
//! Wire layout (native Windows HID bytes, including leading Report ID):
//! - `[0]`: Report ID (`4` wired USB, `5` wireless `NearLink` dongle)
//! - `[1..3]`: 16-bit little-endian request code (`1..=65535`, skipping reserved async event headers)
//! - `[3]`: Command ID (`0x1A` = `power_info`; `0xFF` is ATK HUB's failure sentinel)
//! - `[4..8]`: Protocol header / reserved bytes (`DATA_OFFSET = 7` in 63-byte payload)
//! - `[8..]`: Response data (`[8]` = battery percent, `[9]` = charging code)

pub const REPORT_LEN: usize = 64;
pub const WIRED_REPORT_ID: u8 = 4;
pub const WIRELESS_REPORT_ID: u8 = 5;
pub const CMD_POWER_INFO: u8 = 0x1a;
const DATA_START: usize = 8;

/// Little-endian `[payload[0], payload[1]]` headers used by EVISION asynchronous events
/// in ATK HUB's `HZ.handleInputReport`.
const ASYNC_SLEEP_ZERO_CODE: u16 = 0x000c;
const ASYNC_DPI_CODE: u16 = 0x0401;
const ASYNC_SLEEP_FE_CODE: u16 = 0xfe0c;
const ASYNC_PAIR_SUCCESS_CODE: u16 = 0xff0c;

/// Classification of an incoming 64-byte EVISION HID input report against an in-flight query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Response<'a> {
    /// Matched in-flight response; slice starts at native `[8]` (`DATA_OFFSET = 7`).
    Data(&'a [u8]),
    /// All-zero 63-byte payload for the expected Report ID (mirrors ATK HUB `YH()`).
    Disconnected,
    /// Matched in-flight request carried an explicit error sentinel (`report[3] == 0xFF`).
    DeviceError(u8),
    /// Wrong report ID, wrong length, asynchronous device event, or mismatched request code.
    Unrelated,
}

pub const fn is_valid_report_id(report_id: u8) -> bool {
    matches!(report_id, WIRED_REPORT_ID | WIRELESS_REPORT_ID)
}

/// Returns `true` if `code` is zero or collides with a known EVISION async event header.
pub const fn is_reserved_request_code(code: u16) -> bool {
    matches!(
        code,
        0 | ASYNC_SLEEP_ZERO_CODE | ASYNC_DPI_CODE | ASYNC_SLEEP_FE_CODE | ASYNC_PAIR_SUCCESS_CODE
    )
}

/// Advances a 16-bit request code, skipping `0` and known async event header codes.
pub const fn next_request_code(mut current: u16) -> u16 {
    loop {
        current = current.wrapping_add(1);
        if !is_reserved_request_code(current) {
            return current;
        }
    }
}

/// Builds a read-only 64-byte `power_info` query report.
/// Returns `None` for unsupported Report IDs or reserved request codes.
pub const fn battery_request(report_id: u8, request_code: u16) -> Option<[u8; REPORT_LEN]> {
    if !is_valid_report_id(report_id) || is_reserved_request_code(request_code) {
        return None;
    }
    let mut report = [0; REPORT_LEN];
    report[0] = report_id;
    let [low, high] = request_code.to_le_bytes();
    report[1] = low;
    report[2] = high;
    report[3] = CMD_POWER_INFO;
    Some(report)
}

/// Returns `true` when the 63-byte payload after the Report ID is all zeros,
/// matching ATK HUB's `YH()` disconnected check.
pub fn is_all_zero_payload(report: &[u8]) -> bool {
    report.len() == REPORT_LEN && report[1..].iter().all(|&byte| byte == 0)
}

/// Returns `true` when a 64-byte native report matches one of the asynchronous
/// device events handled by ATK HUB's `HZ.handleInputReport`.
pub const fn is_async_event(report: &[u8]) -> bool {
    if report.len() != REPORT_LEN {
        return false;
    }
    let header = u16::from_le_bytes([report[1], report[2]]);
    matches!(
        header,
        ASYNC_DPI_CODE | ASYNC_PAIR_SUCCESS_CODE | ASYNC_SLEEP_FE_CODE | ASYNC_SLEEP_ZERO_CODE
    ) || (report[1] == 0 && report[5] == 196)
}

/// Extracts the little-endian 16-bit request code from a 64-byte native report.
pub const fn request_code(report: &[u8]) -> Option<u16> {
    if report.len() != REPORT_LEN {
        return None;
    }
    Some(u16::from_le_bytes([report[1], report[2]]))
}

/// Classifies an incoming native HID report for an in-flight EVISION query.
pub fn classify_response(
    report: &[u8],
    expected_report_id: u8,
    expected_code: u16,
) -> Response<'_> {
    if !is_valid_report_id(expected_report_id)
        || is_reserved_request_code(expected_code)
        || report.len() != REPORT_LEN
        || report[0] != expected_report_id
    {
        return Response::Unrelated;
    }
    if is_all_zero_payload(report) {
        return Response::Disconnected;
    }
    if is_async_event(report) {
        return Response::Unrelated;
    }
    if request_code(report) != Some(expected_code) {
        return Response::Unrelated;
    }
    if report[3] == 0xff {
        return Response::DeviceError(0xff);
    }
    Response::Data(&report[DATA_START..])
}

/// Validates static framing and returns the response data slice starting at native `[8]`.
pub fn data(report: &[u8]) -> Option<&[u8]> {
    if report.len() != REPORT_LEN
        || !is_valid_report_id(report[0])
        || is_all_zero_payload(report)
        || is_async_event(report)
        || request_code(report).is_none_or(is_reserved_request_code)
        || report[3] == 0xff
    {
        return None;
    }
    Some(&report[DATA_START..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_power_info_request_and_rejects_invalid_inputs() {
        let wired = battery_request(WIRED_REPORT_ID, 0x0102).unwrap();
        assert_eq!(wired.len(), REPORT_LEN);
        assert_eq!(wired[0], 4);
        assert_eq!(wired[1], 0x02);
        assert_eq!(wired[2], 0x01);
        assert_eq!(wired[3], 0x1a);
        assert!(wired[4..].iter().all(|&byte| byte == 0));

        let wireless = battery_request(WIRELESS_REPORT_ID, 1).unwrap();
        assert_eq!(wireless[0], 5);
        assert_eq!(wireless[1], 1);
        assert_eq!(wireless[2], 0);
        assert_eq!(wireless[3], 0x1a);

        for bad_id in [0, 8, 255] {
            assert!(battery_request(bad_id, 1).is_none());
        }
        for reserved in [
            0,
            ASYNC_SLEEP_ZERO_CODE,
            ASYNC_DPI_CODE,
            ASYNC_SLEEP_FE_CODE,
            ASYNC_PAIR_SUCCESS_CODE,
        ] {
            assert!(battery_request(WIRELESS_REPORT_ID, reserved).is_none());
        }
    }

    #[test]
    fn next_request_code_skips_zero_and_async_event_headers() {
        assert_eq!(next_request_code(0), 1);
        assert_eq!(next_request_code(u16::MAX), 1);
        assert_eq!(next_request_code(ASYNC_SLEEP_ZERO_CODE - 1), 0x000d);
        assert_eq!(next_request_code(ASYNC_DPI_CODE - 1), 0x0402);
        assert_eq!(next_request_code(ASYNC_SLEEP_FE_CODE - 1), 0xfe0d);
        assert_eq!(next_request_code(ASYNC_PAIR_SUCCESS_CODE - 1), 0xff0d);
    }

    #[test]
    fn classifies_valid_disconnected_error_and_unrelated_responses() {
        let mut response = [0; REPORT_LEN];
        response[0] = WIRELESS_REPORT_ID;
        response[1] = 0x34;
        response[2] = 0x12;
        response[3] = CMD_POWER_INFO;
        response[8] = 85;
        response[9] = 1;

        assert_eq!(
            classify_response(&response, WIRELESS_REPORT_ID, 0x1234),
            Response::Data(&response[DATA_START..])
        );
        assert_eq!(
            classify_response(&response, WIRED_REPORT_ID, 0x1234),
            Response::Unrelated
        );
        assert_eq!(
            classify_response(&response, WIRELESS_REPORT_ID, 0x1235),
            Response::Unrelated
        );
        assert_eq!(
            classify_response(&response, WIRELESS_REPORT_ID, 0),
            Response::Unrelated
        );
        assert_eq!(
            data(&response).map(|slice| (slice[0], slice[1])),
            Some((85, 1))
        );

        let mut zero_payload = [0; REPORT_LEN];
        zero_payload[0] = WIRELESS_REPORT_ID;
        assert_eq!(
            classify_response(&zero_payload, WIRELESS_REPORT_ID, 1),
            Response::Disconnected
        );
        assert!(data(&zero_payload).is_none());

        let mut error_report = [0; REPORT_LEN];
        error_report[0] = WIRED_REPORT_ID;
        error_report[1] = 1;
        error_report[3] = 0xff;
        assert_eq!(
            classify_response(&error_report, WIRED_REPORT_ID, 1),
            Response::DeviceError(0xff)
        );
        assert!(data(&error_report).is_none());

        assert_eq!(
            classify_response(&zero_payload[..63], WIRELESS_REPORT_ID, 1),
            Response::Unrelated
        );
        assert!(data(&zero_payload[..63]).is_none());
    }

    #[test]
    fn rejects_async_events_even_when_request_code_collides() {
        for (low, high, colliding_code) in [
            (1, 4, ASYNC_DPI_CODE),
            (12, 255, ASYNC_PAIR_SUCCESS_CODE),
            (12, 254, ASYNC_SLEEP_FE_CODE),
            (12, 0, ASYNC_SLEEP_ZERO_CODE),
        ] {
            let mut event = [0; REPORT_LEN];
            event[0] = WIRELESS_REPORT_ID;
            event[1] = low;
            event[2] = high;
            assert!(is_async_event(&event));
            assert_eq!(
                classify_response(&event, WIRELESS_REPORT_ID, colliding_code),
                Response::Unrelated
            );
            assert!(data(&event).is_none());
        }

        let mut un_online = [0; REPORT_LEN];
        un_online[0] = WIRELESS_REPORT_ID;
        un_online[1] = 0;
        un_online[5] = 196;
        assert!(is_async_event(&un_online));
        assert_eq!(
            classify_response(&un_online, WIRELESS_REPORT_ID, 1),
            Response::Unrelated
        );
        assert!(data(&un_online).is_none());
    }
}
