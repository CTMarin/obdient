use crate::pid::{Pid, Reading};

const FORMAT_VERSION: u8 = 1;

/// Encodes the readings of one polling cycle as a Readings message, format version 1.
pub fn encode_readings(sequence: u16, readings: &[Reading]) -> Vec<u8> {
    let mut encoded: Vec<u8> = vec![FORMAT_VERSION];
    encoded.extend(sequence.to_le_bytes());

    for reading in readings {
        let (pid, value): (Pid, f32) = pid_and_value(reading);
        encoded.push(value_id(pid));
        encoded.extend(value.to_le_bytes());
    }

    encoded
}

fn value_id(pid: Pid) -> u8 {
    match pid {
        Pid::EngineSpeed => 0x01,
        Pid::VehicleSpeed => 0x02,
        Pid::EngineCoolantTemperature => 0x03,
        Pid::ThrottlePosition => 0x04,
        Pid::FuelTankLevel => 0x05,
    }
}

fn pid_and_value(reading: &Reading) -> (Pid, f32) {
    match reading {
        Reading::EngineSpeed(value) => (Pid::EngineSpeed, *value),
        Reading::VehicleSpeed(value) => (Pid::VehicleSpeed, f32::from(*value)),
        Reading::EngineCoolantTemperature(value) => {
            (Pid::EngineCoolantTemperature, f32::from(*value))
        }
        Reading::ThrottlePosition(value) => (Pid::ThrottlePosition, *value),
        Reading::FuelTankLevel(value) => (Pid::FuelTankLevel, *value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_documented_example_when_encode_readings_then_returns_exact_bytes() {
        let readings: [Reading; 2] = [
            Reading::EngineSpeed(1303.75),
            Reading::EngineCoolantTemperature(-40),
        ];

        let expected: Vec<u8> = vec![
            0x01, // version
            0x07, 0x00, // sequence
            0x01, 0x00, 0xF8, 0xA2, 0x44, // engine speed
            0x03, 0x00, 0x00, 0x20, 0xC2, // coolant temperature
        ];
        let actual: Vec<u8> = encode_readings(7, &readings);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_each_reading_when_encode_readings_then_uses_its_value_id_and_value() {
        let cases: [(Reading, u8, f32); 5] = [
            (Reading::EngineSpeed(740.0), 0x01, 740.0),
            (Reading::VehicleSpeed(255), 0x02, 255.0),
            (Reading::EngineCoolantTemperature(215), 0x03, 215.0),
            (Reading::ThrottlePosition(50.196_08), 0x04, 50.196_08),
            (Reading::FuelTankLevel(100.0), 0x05, 100.0),
        ];

        for (reading, value_id, value) in cases {
            let mut expected: Vec<u8> = vec![0x01, 0x00, 0x00, value_id];
            expected.extend(value.to_le_bytes());
            let actual: Vec<u8> = encode_readings(0, std::slice::from_ref(&reading));

            assert_eq!(actual, expected, "{reading:?}");
        }
    }

    #[test]
    fn given_no_readings_when_encode_readings_then_returns_only_the_header() {
        let expected: Vec<u8> = vec![0x01, 0x00, 0x00];
        let actual: Vec<u8> = encode_readings(0, &[]);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_sequence_with_two_different_bytes_when_encode_readings_then_low_byte_goes_first() {
        let expected: Vec<u8> = vec![0x01, 0x34, 0x12];
        let actual: Vec<u8> = encode_readings(0x1234, &[]);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_highest_sequence_when_encode_readings_then_returns_it_whole() {
        let expected: Vec<u8> = vec![0x01, 0xFF, 0xFF];
        let actual: Vec<u8> = encode_readings(u16::MAX, &[]);

        assert_eq!(actual, expected);
    }
}
