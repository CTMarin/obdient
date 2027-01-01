use crate::{
    pid::{Pid, Reading},
    status::{DeviceState, DeviceStatus},
};

const READINGS_VERSION: u8 = 1;
const STATUS_VERSION: u8 = 1;

/// A decoded Readings message.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadingsMessage {
    pub sequence: u16,
    pub values: Vec<(Pid, f32)>,
}

/// A decoded Status message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusMessage {
    /// `None` for an unknown state.
    pub state: Option<DeviceState>,
    pub offered_pids: Vec<Pid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("unsupported message version: {0}")]
    UnsupportedVersion(u8),
    #[error("malformed message: {0} bytes")]
    MalformedLength(usize),
}

/// Decodes a Readings message, format version 1. Skips the values with an unknown ID.
pub fn decode_readings(bytes: &[u8]) -> Result<ReadingsMessage, DecodeError> {
    let message_length: usize = bytes.len();

    let [version, rest @ ..] = bytes else {
        return Err(DecodeError::MalformedLength(message_length));
    };
    if *version != READINGS_VERSION {
        return Err(DecodeError::UnsupportedVersion(*version));
    }
    let [sequence_low, sequence_high, data @ ..] = rest else {
        return Err(DecodeError::MalformedLength(message_length));
    };
    let sequence: u16 = u16::from_le_bytes([*sequence_low, *sequence_high]);

    let mut values: Vec<(Pid, f32)> = vec![];
    let (records, remainder) = data.as_chunks::<5>();
    if !remainder.is_empty() {
        return Err(DecodeError::MalformedLength(message_length));
    }
    for [value_id, a, b, c, d] in records {
        if let Some(pid) = pid_from_value_id(*value_id) {
            values.push((pid, f32::from_le_bytes([*a, *b, *c, *d])))
        }
    }

    Ok(ReadingsMessage { sequence, values })
}

/// Encodes the readings of one polling cycle as a Readings message, format version 1.
pub fn encode_readings(sequence: u16, readings: &[Reading]) -> Vec<u8> {
    let mut encoded: Vec<u8> = vec![READINGS_VERSION];
    encoded.extend(sequence.to_le_bytes());

    for reading in readings {
        let (pid, value): (Pid, f32) = pid_and_value(reading);
        encoded.push(value_id(pid));
        encoded.extend(value.to_le_bytes());
    }

    encoded
}

/// Decodes a Status message, format version 1. Skips the unknown value IDs.
pub fn decode_status(bytes: &[u8]) -> Result<StatusMessage, DecodeError> {
    let message_length: usize = bytes.len();

    let [version, rest @ ..] = bytes else {
        return Err(DecodeError::MalformedLength(message_length));
    };
    if *version != STATUS_VERSION {
        return Err(DecodeError::UnsupportedVersion(*version));
    }
    let [state, data_length, data @ ..] = rest else {
        return Err(DecodeError::MalformedLength(message_length));
    };

    let value_ids: &[u8] = data
        .get(..usize::from(*data_length))
        .ok_or(DecodeError::MalformedLength(message_length))?;

    Ok(StatusMessage {
        state: state_from_code(*state),
        offered_pids: value_ids
            .iter()
            .filter_map(|value_id| pid_from_value_id(*value_id))
            .collect(),
    })
}

/// Encodes the device status as a Status message, format version 1.
pub fn encode_status(status: &DeviceStatus) -> Vec<u8> {
    let mut encoded: Vec<u8> = vec![STATUS_VERSION];
    encoded.extend(state_code(status.state()).to_le_bytes());
    encoded.push(status.offered_pids().len() as u8);

    for pid in status.offered_pids() {
        encoded.push(value_id(*pid));
    }

    encoded
}

fn state_code(state: DeviceState) -> u8 {
    match state {
        DeviceState::Connecting => 0x01,
        DeviceState::AdapterUnavailable => 0x02,
        DeviceState::VehicleUnavailable => 0x03,
        DeviceState::Connected => 0x04,
    }
}

fn state_from_code(code: u8) -> Option<DeviceState> {
    match code {
        0x01 => Some(DeviceState::Connecting),
        0x02 => Some(DeviceState::AdapterUnavailable),
        0x03 => Some(DeviceState::VehicleUnavailable),
        0x04 => Some(DeviceState::Connected),
        _ => None,
    }
}

pub fn value_id(pid: Pid) -> u8 {
    match pid {
        Pid::EngineSpeed => 0x01,
        Pid::VehicleSpeed => 0x02,
        Pid::EngineCoolantTemperature => 0x03,
        Pid::ThrottlePosition => 0x04,
        Pid::FuelTankLevel => 0x05,
    }
}

fn pid_from_value_id(value_id: u8) -> Option<Pid> {
    match value_id {
        0x01 => Some(Pid::EngineSpeed),
        0x02 => Some(Pid::VehicleSpeed),
        0x03 => Some(Pid::EngineCoolantTemperature),
        0x04 => Some(Pid::ThrottlePosition),
        0x05 => Some(Pid::FuelTankLevel),
        _ => None,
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
    use crate::{error::ObdError, session::SessionEvent};

    use super::*;

    fn status_after(event: SessionEvent<'_>) -> DeviceStatus {
        let mut status: DeviceStatus = DeviceStatus::default();
        status.apply_event(&event);
        status
    }

    fn connected_with(supported: &[Pid]) -> DeviceStatus {
        status_after(SessionEvent::VehicleReady {
            supported,
            unsupported: &[],
        })
    }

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

    #[test]
    fn given_documented_example_when_decode_readings_then_returns_its_values() {
        let bytes: [u8; 13] = [
            0x01, // version
            0x07, 0x00, // sequence
            0x01, 0x00, 0xF8, 0xA2, 0x44, // engine speed
            0x03, 0x00, 0x00, 0x20, 0xC2, // coolant temperature
        ];

        let expected: Result<ReadingsMessage, DecodeError> = Ok(ReadingsMessage {
            sequence: 7,
            values: vec![
                (Pid::EngineSpeed, 1303.75),
                (Pid::EngineCoolantTemperature, -40.0),
            ],
        });
        let actual: Result<ReadingsMessage, DecodeError> = decode_readings(&bytes);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_every_reading_encoded_when_decode_readings_then_returns_the_same_values() {
        let encoded: Vec<u8> = encode_readings(
            0x1234,
            &[
                Reading::EngineSpeed(740.0),
                Reading::VehicleSpeed(255),
                Reading::EngineCoolantTemperature(215),
                Reading::ThrottlePosition(50.196_08),
                Reading::FuelTankLevel(100.0),
            ],
        );

        let expected: Result<ReadingsMessage, DecodeError> = Ok(ReadingsMessage {
            sequence: 0x1234,
            values: vec![
                (Pid::EngineSpeed, 740.0),
                (Pid::VehicleSpeed, 255.0),
                (Pid::EngineCoolantTemperature, 215.0),
                (Pid::ThrottlePosition, 50.196_08),
                (Pid::FuelTankLevel, 100.0),
            ],
        });
        let actual: Result<ReadingsMessage, DecodeError> = decode_readings(&encoded);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_only_the_header_when_decode_readings_then_returns_no_values() {
        let expected: Result<ReadingsMessage, DecodeError> = Ok(ReadingsMessage {
            sequence: u16::MAX,
            values: vec![],
        });
        let actual: Result<ReadingsMessage, DecodeError> = decode_readings(&[0x01, 0xFF, 0xFF]);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_unknown_value_ids_when_decode_readings_then_skips_only_those_records() {
        let bytes: [u8; 18] = [
            0x01, // version
            0x00, 0x00, // sequence
            0x00, 0x00, 0x00, 0x80, 0x3F, // unused ID
            0x06, 0x00, 0x00, 0x80, 0x3F, // ID of a newer firmware
            0x02, 0x00, 0x00, 0x48, 0x42, // vehicle speed
        ];

        let expected: Result<ReadingsMessage, DecodeError> = Ok(ReadingsMessage {
            sequence: 0,
            values: vec![(Pid::VehicleSpeed, 50.0)],
        });
        let actual: Result<ReadingsMessage, DecodeError> = decode_readings(&bytes);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_every_truncated_length_when_decode_readings_then_fails_unless_records_are_whole() {
        let encoded: Vec<u8> =
            encode_readings(0, &[Reading::EngineSpeed(740.0), Reading::VehicleSpeed(50)]);

        for length in 0..=encoded.len() {
            let is_whole: bool = matches!(length, 3 | 8 | 13);

            let expected: Option<DecodeError> =
                (!is_whole).then_some(DecodeError::MalformedLength(length));
            let actual: Option<DecodeError> = decode_readings(&encoded[..length]).err();

            assert_eq!(actual, expected, "{length} bytes");
        }
    }

    #[test]
    fn given_unknown_version_when_decode_readings_then_rejects_it_whatever_the_length() {
        let cases: [(&[u8], u8); 3] = [
            (&[0x00, 0x00, 0x00], 0),
            (&[0x02], 2),
            (&[0x02, 0x00, 0x00, 0x01], 2),
        ];

        for (bytes, version) in cases {
            let expected: Result<ReadingsMessage, DecodeError> =
                Err(DecodeError::UnsupportedVersion(version));
            let actual: Result<ReadingsMessage, DecodeError> = decode_readings(bytes);

            assert_eq!(actual, expected, "{bytes:02X?}");
        }
    }

    #[test]
    fn given_documented_example_when_encode_status_then_returns_exact_bytes() {
        let status: DeviceStatus = connected_with(&[
            Pid::EngineSpeed,
            Pid::VehicleSpeed,
            Pid::EngineCoolantTemperature,
            Pid::ThrottlePosition,
        ]);

        let expected: Vec<u8> = vec![
            0x01, // version
            0x04, // connected
            0x04, // number of value IDs
            0x01, 0x02, 0x03, 0x04, // value IDs
        ];
        let actual: Vec<u8> = encode_status(&status);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_each_state_when_encode_status_then_uses_its_code_and_an_empty_list() {
        let cases: [(DeviceStatus, u8); 4] = [
            (DeviceStatus::default(), 0x01),
            (
                status_after(SessionEvent::ConnectionLost(
                    &ObdError::AdapterNotResponding,
                )),
                0x02,
            ),
            (
                status_after(SessionEvent::WaitingForVehicle(&ObdError::NoData)),
                0x03,
            ),
            (connected_with(&[]), 0x04),
        ];

        for (status, state_code) in cases {
            let expected: Vec<u8> = vec![0x01, state_code, 0x00];
            let actual: Vec<u8> = encode_status(&status);

            assert_eq!(actual, expected, "{status:?}");
        }
    }

    #[test]
    fn given_vehicle_lost_when_encode_status_then_keeps_the_value_ids() {
        let mut status: DeviceStatus = connected_with(&[Pid::EngineSpeed, Pid::FuelTankLevel]);
        status.apply_event(&SessionEvent::VehicleUnavailable(
            &ObdError::NoVehicleResponse,
        ));

        let expected: Vec<u8> = vec![0x01, 0x03, 0x02, 0x01, 0x05];
        let actual: Vec<u8> = encode_status(&status);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_documented_example_when_decode_status_then_returns_its_state_and_values() {
        let bytes: [u8; 7] = [
            0x01, // version
            0x04, // connected
            0x04, // number of value IDs
            0x01, 0x02, 0x03, 0x04, // value IDs
        ];

        let expected: Result<StatusMessage, DecodeError> = Ok(StatusMessage {
            state: Some(DeviceState::Connected),
            offered_pids: vec![
                Pid::EngineSpeed,
                Pid::VehicleSpeed,
                Pid::EngineCoolantTemperature,
                Pid::ThrottlePosition,
            ],
        });
        let actual: Result<StatusMessage, DecodeError> = decode_status(&bytes);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_each_state_encoded_when_decode_status_then_returns_the_same_state() {
        let cases: [(DeviceStatus, DeviceState); 4] = [
            (DeviceStatus::default(), DeviceState::Connecting),
            (
                status_after(SessionEvent::ConnectionLost(
                    &ObdError::AdapterNotResponding,
                )),
                DeviceState::AdapterUnavailable,
            ),
            (
                status_after(SessionEvent::WaitingForVehicle(&ObdError::NoData)),
                DeviceState::VehicleUnavailable,
            ),
            (connected_with(&[]), DeviceState::Connected),
        ];

        for (status, state) in cases {
            let expected: Result<StatusMessage, DecodeError> = Ok(StatusMessage {
                state: Some(state),
                offered_pids: vec![],
            });
            let actual: Result<StatusMessage, DecodeError> = decode_status(&encode_status(&status));

            assert_eq!(actual, expected, "{status:?}");
        }
    }

    #[test]
    fn given_unknown_state_when_decode_status_then_has_no_state_and_keeps_the_values() {
        for state_code in [0x00, 0x05] {
            let expected: Result<StatusMessage, DecodeError> = Ok(StatusMessage {
                state: None,
                offered_pids: vec![Pid::FuelTankLevel],
            });
            let actual: Result<StatusMessage, DecodeError> =
                decode_status(&[0x01, state_code, 0x01, 0x05]);

            assert_eq!(actual, expected, "state {state_code}");
        }
    }

    #[test]
    fn given_unknown_value_id_when_decode_status_then_skips_only_that_one() {
        let expected: Result<StatusMessage, DecodeError> = Ok(StatusMessage {
            state: Some(DeviceState::Connected),
            offered_pids: vec![Pid::EngineSpeed, Pid::VehicleSpeed],
        });
        let actual: Result<StatusMessage, DecodeError> =
            decode_status(&[0x01, 0x04, 0x03, 0x01, 0x06, 0x02]);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_bytes_after_the_list_when_decode_status_then_ignores_them() {
        let expected: Result<StatusMessage, DecodeError> = Ok(StatusMessage {
            state: Some(DeviceState::Connected),
            offered_pids: vec![Pid::EngineSpeed],
        });
        let actual: Result<StatusMessage, DecodeError> =
            decode_status(&[0x01, 0x04, 0x01, 0x01, 0x02, 0x03]);

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_every_truncated_length_when_decode_status_then_fails() {
        let encoded: Vec<u8> =
            encode_status(&connected_with(&[Pid::EngineSpeed, Pid::VehicleSpeed]));

        for length in 0..encoded.len() {
            let expected: Result<StatusMessage, DecodeError> =
                Err(DecodeError::MalformedLength(length));
            let actual: Result<StatusMessage, DecodeError> = decode_status(&encoded[..length]);

            assert_eq!(actual, expected, "{length} bytes");
        }
    }

    #[test]
    fn given_unknown_version_when_decode_status_then_rejects_it_whatever_the_length() {
        let cases: [(&[u8], u8); 3] = [
            (&[0x00, 0x04, 0x00], 0),
            (&[0x02], 2),
            (&[0x02, 0x04, 0x01], 2),
        ];

        for (bytes, version) in cases {
            let expected: Result<StatusMessage, DecodeError> =
                Err(DecodeError::UnsupportedVersion(version));
            let actual: Result<StatusMessage, DecodeError> = decode_status(bytes);

            assert_eq!(actual, expected, "{bytes:02X?}");
        }
    }
}
