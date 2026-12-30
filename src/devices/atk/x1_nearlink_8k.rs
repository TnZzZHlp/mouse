//! EVISION `power_info` response for ATK X1 `NearLink` 8K;
//! see `docs/ATK X1 NearLink 8K/PROTOCOL.md`.
use crate::{
    devices::{MouseDriver, ReadMethod, protocols::evision},
    model::{Battery, Charging, HidDescriptor},
};

pub struct X1Nearlink8k;

impl MouseDriver for X1Nearlink8k {
    fn id(&self) -> &'static str {
        "atk-x1-nearlink-8k"
    }
    fn name(&self) -> &'static str {
        "ATK X1 NearLink 8K"
    }
    fn matches(&self, descriptor: HidDescriptor) -> bool {
        descriptor.vendor_id == 0x373b
            && descriptor.usage == 1
            && matches!(
                (descriptor.product_id, descriptor.usage_page),
                (0x108b, 0xffb0) | (0x108c, 0xffb3)
            )
    }
    fn connection_priority(&self, descriptor: HidDescriptor) -> u8 {
        if descriptor.product_id == 0x108b {
            2
        } else {
            1
        }
    }
    fn input_report_len(&self) -> usize {
        evision::REPORT_LEN
    }
    fn read_method(&self, descriptor: HidDescriptor) -> ReadMethod {
        let report_id = if descriptor.product_id == 0x108b {
            evision::WIRED_REPORT_ID
        } else {
            evision::WIRELESS_REPORT_ID
        };
        ReadMethod::EvisionBatteryQuery { report_id }
    }
    fn decode(&self, report: &[u8]) -> Option<Battery> {
        decode(report)
    }
}

pub fn decode(report: &[u8]) -> Option<Battery> {
    let data = evision::data(report)?;
    if data.len() < 2 || data[0] > 100 {
        return None;
    }
    Some(Battery {
        percent: data[0],
        charging: match data[1] {
            0 => Charging::Discharging,
            1 => Charging::Active,
            value => Charging::Unknown(value),
        },
        raw_charging: data[1],
        dpi: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report(report_id: u8, request_code: u16, percent: u8, charging: u8) -> [u8; 64] {
        let mut report = [0; 64];
        report[0] = report_id;
        let [low, high] = request_code.to_le_bytes();
        report[1] = low;
        report[2] = high;
        report[3] = evision::CMD_POWER_INFO;
        report[8] = percent;
        report[9] = charging;
        report
    }

    #[test]
    fn decodes_wired_and_wireless_battery_and_charging_states() {
        for report_id in [evision::WIRED_REPORT_ID, evision::WIRELESS_REPORT_ID] {
            for (code, state) in [
                (0, Charging::Discharging),
                (1, Charging::Active),
                (2, Charging::Unknown(2)),
            ] {
                for percent in [0, 50, 100] {
                    let report = sample_report(report_id, 1, percent, code);
                    let battery = X1Nearlink8k.decode(&report).unwrap();
                    assert_eq!(battery.percent, percent);
                    assert_eq!(battery.charging, state);
                    assert_eq!(battery.raw_charging, code);
                    assert_eq!(battery.dpi, None);
                }
            }
        }
    }

    #[test]
    fn rejects_invalid_lengths_report_ids_zero_payloads_and_out_of_range_battery() {
        let valid = sample_report(evision::WIRED_REPORT_ID, 7, 88, 1);
        for size in 0..valid.len() {
            assert!(decode(&valid[..size]).is_none());
        }

        let mut wrong_id = valid;
        wrong_id[0] = 8;
        assert!(decode(&wrong_id).is_none());

        let mut zero_req = valid;
        zero_req[1] = 0;
        zero_req[2] = 0;
        assert!(decode(&zero_req).is_none());

        let mut error_status = valid;
        error_status[3] = 0xff;
        assert!(decode(&error_status).is_none());

        let mut out_of_range = valid;
        out_of_range[8] = 101;
        assert!(decode(&out_of_range).is_none());

        let mut all_zero_payload = [0; 64];
        all_zero_payload[0] = evision::WIRELESS_REPORT_ID;
        assert!(decode(&all_zero_payload).is_none());
    }

    #[test]
    fn matches_only_verified_x1_nearlink_8k_collections() {
        let wired = HidDescriptor {
            vendor_id: 0x373b,
            product_id: 0x108b,
            usage_page: 0xffb0,
            usage: 1,
        };
        let wireless = HidDescriptor {
            product_id: 0x108c,
            usage_page: 0xffb3,
            ..wired
        };

        assert!(X1Nearlink8k.matches(wired));
        assert_eq!(X1Nearlink8k.connection_priority(wired), 2);
        assert_eq!(
            X1Nearlink8k.read_method(wired),
            ReadMethod::EvisionBatteryQuery { report_id: 4 }
        );

        assert!(X1Nearlink8k.matches(wireless));
        assert_eq!(X1Nearlink8k.connection_priority(wireless), 1);
        assert_eq!(
            X1Nearlink8k.read_method(wireless),
            ReadMethod::EvisionBatteryQuery { report_id: 5 }
        );

        for usage_page in [1, 0xff02, 0xff04, 0xff05, 0xffb1, 0xffb2, 0xffb3, 0xffb4] {
            assert!(!X1Nearlink8k.matches(HidDescriptor {
                usage_page,
                ..wired
            }));
        }
        for usage_page in [1, 0xff02, 0xff04, 0xff05, 0xffb0, 0xffb1, 0xffb2, 0xffb4] {
            assert!(!X1Nearlink8k.matches(HidDescriptor {
                usage_page,
                ..wireless
            }));
        }
        assert!(!X1Nearlink8k.matches(HidDescriptor { usage: 2, ..wired }));
        assert!(!X1Nearlink8k.matches(HidDescriptor {
            usage: 2,
            ..wireless
        }));
        for product_id in [0x1016, 0x101a, 0x101b, 0x1156, 0x1179, 0x11b5] {
            assert!(!X1Nearlink8k.matches(HidDescriptor {
                product_id,
                ..wired
            }));
            assert!(!X1Nearlink8k.matches(HidDescriptor {
                product_id,
                ..wireless
            }));
        }
        assert!(!X1Nearlink8k.matches(HidDescriptor {
            vendor_id: 0x24ae,
            ..wired
        }));
    }
}
