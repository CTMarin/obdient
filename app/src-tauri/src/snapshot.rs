use std::time::{Duration, SystemTime};

use obdient::{
    pid::Pid,
    status::DeviceState,
    wire_format::{ReadingsMessage, StatusMessage},
};
use serde::Serialize;

/// A reading older than this isn't live. The board polls about once per second.
const MAX_AGE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "condition", content = "value")]
enum Condition {
    /// The vehicle doesn't offer this value.
    Unavailable,
    /// No reading has arrived yet.
    Waiting,
    Live(f32),
    Old(f32),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct Metrics {
    engine_speed: Condition,
    vehicle_speed: Condition,
    coolant_temperature: Condition,
    throttle_position: Condition,
    fuel_tank_level: Condition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Disconnected,
    /// The last state that the board sent. `None` is a state of a newer firmware.
    Ready(Option<DeviceState>),
}

/// What the app knows about the board. The counters continue after a reconnection.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    link: Link,
    received: u32,
    offered_pids: Vec<Pid>,
    lost: u32,
    reconnections: u32,
    last_readings: Vec<LastReading>,
    last_message_at: Option<SystemTime>,
    last_sequence: Option<u16>,
    /// Whether the last readings couldn't be saved.
    pub recording_failed: bool,
}

/// What the page receives. It is calculated from the snapshot at a given time.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SnapshotView {
    state: LinkState,
    metrics: Metrics,
    received: u32,
    lost: u32,
    reconnections: u32,
    recording_failed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
enum LinkState {
    Disconnected,
    Connecting,
    AdapterUnavailable,
    VehicleUnavailable,
    Connected,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct LastReading {
    pid: Pid,
    value: f32,
    received_at: SystemTime,
}

impl Snapshot {
    pub fn new() -> Self {
        Self {
            link: Link::Disconnected,
            received: 0,
            offered_pids: vec![],
            lost: 0,
            reconnections: 0,
            last_readings: vec![],
            last_message_at: None,
            last_sequence: None,
            recording_failed: false,
        }
    }

    pub fn view(&self, now: SystemTime) -> SnapshotView {
        let state: LinkState = match self.link {
            Link::Disconnected => LinkState::Disconnected,
            Link::Ready(None) => LinkState::Unknown,
            Link::Ready(Some(DeviceState::Connecting)) => LinkState::Connecting,
            Link::Ready(Some(DeviceState::AdapterUnavailable)) => LinkState::AdapterUnavailable,
            Link::Ready(Some(DeviceState::VehicleUnavailable)) => LinkState::VehicleUnavailable,
            Link::Ready(Some(DeviceState::Connected)) => LinkState::Connected,
        };

        SnapshotView {
            state,
            metrics: Metrics {
                engine_speed: self.condition(Pid::EngineSpeed, now),
                vehicle_speed: self.condition(Pid::VehicleSpeed, now),
                coolant_temperature: self.condition(Pid::EngineCoolantTemperature, now),
                throttle_position: self.condition(Pid::ThrottlePosition, now),
                fuel_tank_level: self.condition(Pid::FuelTankLevel, now),
            },
            received: self.received,
            lost: self.lost,
            reconnections: self.reconnections,
            recording_failed: self.recording_failed,
        }
    }

    fn condition(&self, pid: Pid, now: SystemTime) -> Condition {
        // An empty list only means "no values" when the vehicle answers.
        let list_is_known: bool =
            !self.offered_pids.is_empty() || self.link == Link::Ready(Some(DeviceState::Connected));
        if list_is_known && !self.offered_pids.contains(&pid) {
            return Condition::Unavailable;
        }

        let Some(reading) = self.last_readings.iter().find(|reading| reading.pid == pid) else {
            return Condition::Waiting;
        };

        let device_is_live: bool =
            matches!(self.link, Link::Ready(None | Some(DeviceState::Connected)));
        let is_recent: bool = now
            .duration_since(reading.received_at)
            .is_ok_and(|age| age < MAX_AGE);
        let is_in_last_message: bool = self.last_message_at == Some(reading.received_at);

        if device_is_live && is_recent && is_in_last_message {
            Condition::Live(reading.value)
        } else {
            Condition::Old(reading.value)
        }
    }

    pub fn apply_status(&mut self, message: &StatusMessage) {
        self.link = Link::Ready(message.state);
        self.offered_pids = message.offered_pids.clone();
    }

    pub fn apply_readings(&mut self, message: &ReadingsMessage, now: SystemTime) {
        if let Some(last_sequence) = self.last_sequence {
            let expected_sequence: u16 = last_sequence.wrapping_add(1);
            self.lost += u32::from(message.sequence.wrapping_sub(expected_sequence));
        }
        self.last_sequence = Some(message.sequence);
        self.received += 1;
        self.last_message_at = Some(now);
        for &(pid, value) in &message.values {
            let new_reading: LastReading = LastReading {
                pid,
                value,
                received_at: now,
            };

            match self
                .last_readings
                .iter_mut()
                .find(|reading| reading.pid == pid)
            {
                Some(reading) => *reading = new_reading,
                None => self.last_readings.push(new_reading),
            }
        }
    }

    pub fn reconnect(&mut self) {
        self.reconnections += 1;
    }

    pub fn disconnect(&mut self) {
        self.link = Link::Disconnected;
        self.last_sequence = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn counters_after(sequences: &[u16]) -> (u32, u32) {
        let mut snapshot: Snapshot = Snapshot::new();
        for sequence in sequences {
            snapshot.apply_readings(
                &ReadingsMessage {
                    sequence: *sequence,
                    values: vec![],
                },
                SystemTime::UNIX_EPOCH,
            );
        }
        (snapshot.received, snapshot.lost)
    }

    #[test]
    fn given_a_status_when_view_then_shows_the_state_of_the_device() {
        let cases: [(Option<DeviceState>, LinkState); 5] = [
            (Some(DeviceState::Connecting), LinkState::Connecting),
            (
                Some(DeviceState::AdapterUnavailable),
                LinkState::AdapterUnavailable,
            ),
            (
                Some(DeviceState::VehicleUnavailable),
                LinkState::VehicleUnavailable,
            ),
            (Some(DeviceState::Connected), LinkState::Connected),
            // A state of a newer firmware: the board is there, so it isn't disconnected.
            (None, LinkState::Unknown),
        ];

        for (state, expected) in cases {
            let mut snapshot: Snapshot = Snapshot::new();
            snapshot.apply_status(&StatusMessage {
                state,
                offered_pids: vec![],
            });

            assert_eq!(snapshot.view(NOW).state, expected, "{state:?}");
        }
    }

    #[test]
    fn given_a_disconnection_when_view_then_shows_disconnected() {
        let mut snapshot: Snapshot = Snapshot::new();
        snapshot.apply_status(&StatusMessage {
            state: Some(DeviceState::Connected),
            offered_pids: vec![],
        });
        snapshot.disconnect();

        assert_eq!(snapshot.view(NOW).state, LinkState::Disconnected);
    }

    #[test]
    fn given_sequences_when_apply_readings_then_counts_received_and_lost() {
        let cases: [(&[u16], (u32, u32)); 5] = [
            (&[], (0, 0)),
            (&[900], (1, 0)),
            (&[900, 901, 902], (3, 0)),
            (&[900, 901, 905], (3, 3)),
            (&[65534, 65535, 0, 2], (4, 1)),
        ];

        for (sequences, expected) in cases {
            assert_eq!(counters_after(sequences), expected, "{sequences:?}");
        }
    }

    #[test]
    fn given_a_disconnection_when_apply_readings_then_keeps_the_counters_without_false_losses() {
        // The board starts again at 0 after losing power, or goes on if only the link was lost.
        for first_sequence_after in [0, 950] {
            let mut snapshot: Snapshot = Snapshot::new();
            for sequence in [900, 902] {
                snapshot.apply_readings(
                    &ReadingsMessage {
                        sequence,
                        values: vec![],
                    },
                    SystemTime::UNIX_EPOCH,
                );
            }
            snapshot.disconnect();
            snapshot.reconnect();
            for sequence in [first_sequence_after, first_sequence_after + 2] {
                snapshot.apply_readings(
                    &ReadingsMessage {
                        sequence,
                        values: vec![],
                    },
                    SystemTime::UNIX_EPOCH,
                );
            }

            let expected: (u32, u32, u32) = (4, 2, 1);
            let actual: (u32, u32, u32) =
                (snapshot.received, snapshot.lost, snapshot.reconnections);

            assert_eq!(actual, expected, "{first_sequence_after}");
        }
    }

    #[test]
    fn given_new_readings_when_apply_readings_then_keeps_the_last_one_of_each_value() {
        let first_at: SystemTime = SystemTime::UNIX_EPOCH;
        let second_at: SystemTime = first_at + Duration::from_secs(1);
        let mut snapshot: Snapshot = Snapshot::new();
        snapshot.apply_readings(
            &ReadingsMessage {
                sequence: 0,
                values: vec![
                    (Pid::EngineSpeed, 740.0),
                    (Pid::EngineCoolantTemperature, 90.0),
                ],
            },
            first_at,
        );
        snapshot.apply_readings(
            &ReadingsMessage {
                sequence: 1,
                values: vec![(Pid::EngineSpeed, 800.0), (Pid::VehicleSpeed, 50.0)],
            },
            second_at,
        );

        let expected: Vec<LastReading> = [
            (Pid::EngineSpeed, 800.0, second_at),
            (Pid::EngineCoolantTemperature, 90.0, first_at),
            (Pid::VehicleSpeed, 50.0, second_at),
        ]
        .map(|(pid, value, received_at)| LastReading {
            pid,
            value,
            received_at,
        })
        .to_vec();

        assert_eq!(snapshot.last_readings, expected);
        assert_eq!(snapshot.last_message_at, Some(second_at));
    }

    const NOW: SystemTime = SystemTime::UNIX_EPOCH;

    fn status(state: Option<DeviceState>, offered_pids: Vec<Pid>) -> StatusMessage {
        StatusMessage {
            state,
            offered_pids,
        }
    }

    /// The vehicle offers both speeds, and only the vehicle speed has arrived.
    fn with_speed_reading() -> Snapshot {
        let mut snapshot: Snapshot = Snapshot::new();
        snapshot.apply_status(&status(
            Some(DeviceState::Connected),
            vec![Pid::VehicleSpeed, Pid::EngineSpeed],
        ));
        snapshot.apply_readings(
            &ReadingsMessage {
                sequence: 0,
                values: vec![(Pid::VehicleSpeed, 50.0)],
            },
            NOW,
        );
        snapshot
    }

    #[test]
    fn given_a_connected_vehicle_when_condition_then_tells_live_waiting_and_unavailable() {
        let cases: [(Pid, Condition); 3] = [
            (Pid::VehicleSpeed, Condition::Live(50.0)),
            (Pid::EngineSpeed, Condition::Waiting),
            (Pid::FuelTankLevel, Condition::Unavailable),
        ];

        for (pid, expected) in cases {
            assert_eq!(
                with_speed_reading().condition(pid, NOW),
                expected,
                "{pid:?}"
            );
        }
    }

    #[test]
    fn given_an_empty_offered_list_when_condition_then_depends_on_the_vehicle() {
        let cases: [(DeviceState, Condition); 2] = [
            (DeviceState::Connecting, Condition::Waiting),
            (DeviceState::Connected, Condition::Unavailable),
        ];

        for (state, expected) in cases {
            let mut snapshot: Snapshot = Snapshot::new();
            snapshot.apply_status(&status(Some(state), vec![]));

            assert_eq!(
                snapshot.condition(Pid::VehicleSpeed, NOW),
                expected,
                "{state:?}"
            );
        }
    }

    #[test]
    fn given_a_value_missing_from_the_last_message_when_condition_then_is_old() {
        let one_second_later: SystemTime = NOW + Duration::from_secs(1);
        let mut snapshot: Snapshot = with_speed_reading();
        snapshot.apply_readings(
            &ReadingsMessage {
                sequence: 1,
                values: vec![],
            },
            one_second_later,
        );

        assert_eq!(
            snapshot.condition(Pid::VehicleSpeed, one_second_later),
            Condition::Old(50.0)
        );
    }

    #[test]
    fn given_no_more_messages_when_condition_then_turns_old_at_the_maximum_age() {
        let snapshot: Snapshot = with_speed_reading();
        let last_live: SystemTime = NOW + MAX_AGE - Duration::from_millis(1);

        assert_eq!(
            snapshot.condition(Pid::VehicleSpeed, last_live),
            Condition::Live(50.0)
        );
        assert_eq!(
            snapshot.condition(Pid::VehicleSpeed, NOW + MAX_AGE),
            Condition::Old(50.0)
        );
    }

    #[test]
    fn given_a_state_when_condition_then_is_old_if_the_vehicle_is_not_answering() {
        let cases: [(Option<DeviceState>, Condition); 5] = [
            (Some(DeviceState::Connecting), Condition::Old(50.0)),
            (Some(DeviceState::AdapterUnavailable), Condition::Old(50.0)),
            (Some(DeviceState::VehicleUnavailable), Condition::Old(50.0)),
            (Some(DeviceState::Connected), Condition::Live(50.0)),
            (None, Condition::Live(50.0)),
        ];

        for (state, expected) in cases {
            let mut snapshot: Snapshot = with_speed_reading();
            snapshot.apply_status(&status(state, vec![Pid::VehicleSpeed]));

            assert_eq!(
                snapshot.condition(Pid::VehicleSpeed, NOW),
                expected,
                "{state:?}"
            );
        }
    }

    #[test]
    fn given_a_disconnection_when_condition_then_is_old() {
        let mut snapshot: Snapshot = with_speed_reading();
        snapshot.disconnect();

        assert_eq!(
            snapshot.condition(Pid::VehicleSpeed, NOW),
            Condition::Old(50.0)
        );
    }

    #[test]
    fn given_every_value_when_view_then_each_one_is_in_its_own_metric() {
        let values: Vec<(Pid, f32)> = vec![
            (Pid::EngineSpeed, 1.0),
            (Pid::VehicleSpeed, 2.0),
            (Pid::EngineCoolantTemperature, 3.0),
            (Pid::ThrottlePosition, 4.0),
            (Pid::FuelTankLevel, 5.0),
        ];
        let offered_pids: Vec<Pid> = values.iter().map(|(pid, _)| *pid).collect();
        let mut snapshot: Snapshot = Snapshot::new();
        snapshot.apply_status(&status(Some(DeviceState::Connected), offered_pids));
        snapshot.apply_readings(
            &ReadingsMessage {
                sequence: 0,
                values,
            },
            NOW,
        );

        let expected: Metrics = Metrics {
            engine_speed: Condition::Live(1.0),
            vehicle_speed: Condition::Live(2.0),
            coolant_temperature: Condition::Live(3.0),
            throttle_position: Condition::Live(4.0),
            fuel_tank_level: Condition::Live(5.0),
        };

        assert_eq!(snapshot.view(NOW).metrics, expected);
    }
}
