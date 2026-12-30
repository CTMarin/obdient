use obdient::{
    pid::Pid,
    status::DeviceState,
    wire_format::{ReadingsMessage, StatusMessage},
};
use serde::Serialize;

/// What the page shows. The counters continue after a reconnection.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    state: &'static str,
    received: u32,
    lost: u32,
    reconnections: u32,
    readings: Vec<NamedReading>,
    #[serde(skip)]
    last_sequence: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct NamedReading {
    name: &'static str,
    value: f32,
}

impl Snapshot {
    pub fn new() -> Self {
        Self {
            state: "Waiting for the status",
            received: 0,
            lost: 0,
            reconnections: 0,
            readings: vec![],
            last_sequence: None,
        }
    }

    pub fn apply_status(&mut self, message: &StatusMessage) {
        self.state = match message.state {
            Some(DeviceState::Connecting) => "Looking for the vehicle",
            Some(DeviceState::AdapterUnavailable) => "The adapter doesn't answer",
            Some(DeviceState::VehicleUnavailable) => "The vehicle doesn't answer",
            Some(DeviceState::Connected) => "Connected to the vehicle",
            None => "Unknown",
        };
    }

    pub fn apply_readings(&mut self, message: &ReadingsMessage) {
        if let Some(last_sequence) = self.last_sequence {
            let expected_sequence: u16 = last_sequence.wrapping_add(1);
            self.lost += u32::from(message.sequence.wrapping_sub(expected_sequence));
        }
        self.last_sequence = Some(message.sequence);
        self.received += 1;
        self.readings = message
            .values
            .iter()
            .map(|(pid, value)| NamedReading {
                name: name(*pid),
                value: *value,
            })
            .collect();
    }

    pub fn reconnect(&mut self) {
        self.reconnections += 1;
    }

    pub fn disconnect(&mut self) {
        self.state = "Disconnected";
        self.last_sequence = None;
    }
}

fn name(pid: Pid) -> &'static str {
    match pid {
        Pid::EngineSpeed => "Engine speed (rpm)",
        Pid::VehicleSpeed => "Vehicle speed (km/h)",
        Pid::EngineCoolantTemperature => "Coolant (°C)",
        Pid::ThrottlePosition => "Throttle (%)",
        Pid::FuelTankLevel => "Fuel (%)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counters_after(sequences: &[u16]) -> (u32, u32) {
        let mut snapshot: Snapshot = Snapshot::new();
        for sequence in sequences {
            snapshot.apply_readings(&ReadingsMessage {
                sequence: *sequence,
                values: vec![],
            });
        }
        (snapshot.received, snapshot.lost)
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
                snapshot.apply_readings(&ReadingsMessage {
                    sequence,
                    values: vec![],
                });
            }
            snapshot.disconnect();
            snapshot.reconnect();
            for sequence in [first_sequence_after, first_sequence_after + 2] {
                snapshot.apply_readings(&ReadingsMessage {
                    sequence,
                    values: vec![],
                });
            }

            let expected: (u32, u32, u32) = (4, 2, 1);
            let actual: (u32, u32, u32) =
                (snapshot.received, snapshot.lost, snapshot.reconnections);

            assert_eq!(actual, expected, "{first_sequence_after}");
        }
    }

    #[test]
    fn given_new_readings_when_apply_readings_then_replaces_the_previous_ones() {
        let mut snapshot: Snapshot = Snapshot::new();
        for (sequence, pid, value) in [(0, Pid::EngineSpeed, 740.0), (1, Pid::VehicleSpeed, 50.0)] {
            snapshot.apply_readings(&ReadingsMessage {
                sequence,
                values: vec![(pid, value)],
            });
        }

        let expected: Vec<NamedReading> = vec![NamedReading {
            name: "Vehicle speed (km/h)",
            value: 50.0,
        }];

        assert_eq!(snapshot.readings, expected);
    }
}
