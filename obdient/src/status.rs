use crate::{error::ObdError, pid::Pid, session::SessionEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceState {
    #[default]
    Connecting,
    AdapterUnavailable,
    VehicleUnavailable,
    Connected,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceStatus {
    state: DeviceState,
    offered_pids: Vec<Pid>,
}

impl DeviceStatus {
    pub fn state(&self) -> DeviceState {
        self.state
    }

    pub fn offered_pids(&self) -> &[Pid] {
        &self.offered_pids
    }

    /// Returns whether the status changed.
    pub fn apply_event(&mut self, event: &SessionEvent) -> bool {
        let previous: DeviceStatus = self.clone();

        match event {
            SessionEvent::AdapterReady | SessionEvent::Reconnected => {
                self.state = DeviceState::Connecting;
            }
            SessionEvent::WaitingForVehicle(_) | SessionEvent::VehicleUnavailable(_) => {
                self.state = DeviceState::VehicleUnavailable;
            }
            SessionEvent::VehicleReady { supported, .. } => {
                self.state = DeviceState::Connected;
                self.offered_pids = supported.to_vec();
            }
            SessionEvent::Report(report) => {
                self.state = DeviceState::Connected;
                self.offered_pids
                    .retain(|pid| !report.newly_unavailable.contains(pid));
            }
            SessionEvent::ConnectionLost(_) => self.state = DeviceState::AdapterUnavailable,
            SessionEvent::ReconnectAttemptFailed { .. } => {}
        }

        *self != previous
    }

    /// Returns whether the status changed.
    pub fn apply_session_end(&mut self, result: &Result<(), ObdError>) -> bool {
        let previous: DeviceStatus = self.clone();

        match result {
            // No PIDs left to poll: the vehicle answers but offers no values.
            Ok(()) => {
                self.state = DeviceState::Connected;
                self.offered_pids.clear();
            }
            Err(_) => self.state = DeviceState::AdapterUnavailable,
        }

        *self != previous
    }
}

#[cfg(test)]
mod tests {
    use crate::poller::CycleReport;

    use super::*;

    const SUPPORTED: [Pid; 2] = [Pid::EngineSpeed, Pid::VehicleSpeed];

    fn status(state: DeviceState, offered_pids: &[Pid]) -> DeviceStatus {
        DeviceStatus {
            state,
            offered_pids: offered_pids.to_vec(),
        }
    }

    /// Applies one event and returns whether the status changed, and the status after it.
    fn after_event(mut status: DeviceStatus, event: SessionEvent<'_>) -> (bool, DeviceStatus) {
        let changed: bool = status.apply_event(&event);
        (changed, status)
    }

    /// Same as `after_event`, for the end of a session.
    fn after_session_end(
        mut status: DeviceStatus,
        result: Result<(), ObdError>,
    ) -> (bool, DeviceStatus) {
        let changed: bool = status.apply_session_end(&result);
        (changed, status)
    }

    #[test]
    fn given_new_status_when_created_then_is_connecting_without_pids() {
        let expected: DeviceStatus = status(DeviceState::Connecting, &[]);
        let actual: DeviceStatus = DeviceStatus::default();

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_adapter_unavailable_when_adapter_ready_then_is_connecting_and_keeps_pids() {
        let expected = (true, status(DeviceState::Connecting, &SUPPORTED));
        let actual = after_event(
            status(DeviceState::AdapterUnavailable, &SUPPORTED),
            SessionEvent::AdapterReady,
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_connecting_when_waiting_for_vehicle_then_is_vehicle_unavailable_and_keeps_pids() {
        let expected = (true, status(DeviceState::VehicleUnavailable, &SUPPORTED));
        let actual = after_event(
            status(DeviceState::Connecting, &SUPPORTED),
            SessionEvent::WaitingForVehicle(&ObdError::NoData),
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_known_pids_when_vehicle_ready_then_is_connected_and_replaces_them() {
        let expected = (
            true,
            status(DeviceState::Connected, &[Pid::ThrottlePosition]),
        );
        let actual = after_event(
            status(DeviceState::Connecting, &SUPPORTED),
            SessionEvent::VehicleReady {
                supported: &[Pid::ThrottlePosition],
                unsupported: &SUPPORTED,
            },
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_vehicle_unavailable_when_report_then_is_connected_and_keeps_pids() {
        let expected = (true, status(DeviceState::Connected, &SUPPORTED));
        let actual = after_event(
            status(DeviceState::VehicleUnavailable, &SUPPORTED),
            SessionEvent::Report(&CycleReport::default()),
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_connected_when_report_drops_a_pid_then_removes_only_that_one() {
        let report: CycleReport = CycleReport {
            newly_unavailable: vec![Pid::EngineSpeed],
            ..CycleReport::default()
        };

        let expected = (true, status(DeviceState::Connected, &[Pid::VehicleSpeed]));
        let actual = after_event(
            status(DeviceState::Connected, &SUPPORTED),
            SessionEvent::Report(&report),
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_connected_when_a_pid_fails_in_the_cycle_then_nothing_changes() {
        let report: CycleReport = CycleReport {
            failures: vec![(Pid::EngineSpeed, ObdError::NoData)],
            ..CycleReport::default()
        };

        let expected = (false, status(DeviceState::Connected, &SUPPORTED));
        let actual = after_event(
            status(DeviceState::Connected, &SUPPORTED),
            SessionEvent::Report(&report),
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_connected_when_vehicle_unavailable_then_changes_state_and_keeps_pids() {
        let expected = (true, status(DeviceState::VehicleUnavailable, &SUPPORTED));
        let actual = after_event(
            status(DeviceState::Connected, &SUPPORTED),
            SessionEvent::VehicleUnavailable(&ObdError::NoVehicleResponse),
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_vehicle_unavailable_when_still_unavailable_then_nothing_changes() {
        let expected = (false, status(DeviceState::VehicleUnavailable, &SUPPORTED));
        let actual = after_event(
            status(DeviceState::VehicleUnavailable, &SUPPORTED),
            SessionEvent::VehicleUnavailable(&ObdError::NoVehicleResponse),
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_connected_when_connection_lost_then_is_adapter_unavailable_and_keeps_pids() {
        let expected = (true, status(DeviceState::AdapterUnavailable, &SUPPORTED));
        let actual = after_event(
            status(DeviceState::Connected, &SUPPORTED),
            SessionEvent::ConnectionLost(&ObdError::AdapterNotResponding),
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_adapter_unavailable_when_reconnect_attempt_fails_then_nothing_changes() {
        let expected = (false, status(DeviceState::AdapterUnavailable, &SUPPORTED));
        let actual = after_event(
            status(DeviceState::AdapterUnavailable, &SUPPORTED),
            SessionEvent::ReconnectAttemptFailed {
                attempt: 1,
                max_attempts: 5,
                error: &ObdError::AdapterNotResponding,
            },
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_adapter_unavailable_when_reconnected_then_is_connecting_and_keeps_pids() {
        let expected = (true, status(DeviceState::Connecting, &SUPPORTED));
        let actual = after_event(
            status(DeviceState::AdapterUnavailable, &SUPPORTED),
            SessionEvent::Reconnected,
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_connecting_when_session_fails_then_is_adapter_unavailable_and_keeps_pids() {
        let expected = (true, status(DeviceState::AdapterUnavailable, &SUPPORTED));
        let actual = after_session_end(
            status(DeviceState::Connecting, &SUPPORTED),
            Err(ObdError::AdapterNotResponding),
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_adapter_unavailable_when_another_session_fails_then_nothing_changes() {
        let expected = (false, status(DeviceState::AdapterUnavailable, &SUPPORTED));
        let actual = after_session_end(
            status(DeviceState::AdapterUnavailable, &SUPPORTED),
            Err(ObdError::AdapterNotResponding),
        );

        assert_eq!(actual, expected);
    }

    #[test]
    fn given_no_pids_left_when_session_ends_then_is_connected_without_pids() {
        let expected = (true, status(DeviceState::Connected, &[]));
        let actual = after_session_end(status(DeviceState::Connecting, &SUPPORTED), Ok(()));

        assert_eq!(actual, expected);
    }
}
