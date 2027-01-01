/// Between readings further apart, the distance is unknown and is not counted.
const MAX_STEP_MS: i64 = 10 * 1000;
const MS_PER_HOUR: f64 = 3_600_000.0;

/// What is needed from a segment to summarize its trip.
pub struct SegmentReadings {
    pub started_at: i64,
    pub ended_at: i64,
    /// The time and the speed of each reading, in order.
    pub speeds: Vec<(i64, f64)>,
}

/// A trip as the page shows it in the list.
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Trip {
    pub id: i64,
    pub started_at: i64,
    pub summary: TripSummary,
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct TripSummary {
    pub distance_km: f64,
    /// Without the stops between segments.
    pub duration_ms: i64,
    pub average_speed: Option<f64>,
    pub maximum_speed: Option<f64>,
}

impl TripSummary {
    pub fn new(segments: &[SegmentReadings]) -> Self {
        let distance_km: f64 = segments
            .iter()
            .map(|segment| distance(&segment.speeds))
            .sum();
        let duration_ms: i64 = segments
            .iter()
            .map(|segment| segment.ended_at - segment.started_at)
            .sum();
        let average_speed: Option<f64> = if duration_ms > 0 {
            Some(distance_km / (duration_ms as f64 / MS_PER_HOUR))
        } else {
            None
        };
        let maximum_speed: Option<f64> = segments
            .iter()
            .flat_map(|segment| &segment.speeds)
            .map(|&(_, speed)| speed)
            .reduce(f64::max);

        Self {
            distance_km,
            duration_ms,
            average_speed,
            maximum_speed,
        }
    }
}

/// The approximate distance of a segment, in km, from the times and speeds of its readings.
fn distance(speeds: &[(i64, f64)]) -> f64 {
    let mut total: f64 = 0.0;
    for pair in speeds.windows(2) {
        let (previous_time, previous_speed) = pair[0];
        let (time, speed) = pair[1];
        let elapsed: i64 = time - previous_time;
        let mean_speed: f64 = (previous_speed + speed) / 2.0;

        if elapsed <= MAX_STEP_MS {
            total += mean_speed / MS_PER_HOUR * elapsed as f64;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_767_000_000_000;

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-6,
            "{actual} instead of {expected}"
        );
    }

    #[test]
    fn given_an_hour_at_a_constant_speed_when_distance_then_is_the_speed() {
        let speeds: Vec<(i64, f64)> = (0..=3600)
            .map(|second| (START + second * 1000, 90.0))
            .collect();

        assert_close(distance(&speeds), 90.0);
    }

    #[test]
    fn given_a_changing_speed_when_distance_then_uses_the_mean_of_each_pair() {
        let speeds: [(i64, f64); 3] = [(START, 0.0), (START + 1000, 36.0), (START + 3000, 72.0)];

        // 18 km/h for 1 s are 5 m, and 54 km/h for 2 s are 30 m.
        assert_close(distance(&speeds), 0.035);
    }

    #[test]
    fn given_a_gap_when_distance_then_counts_it_only_up_to_the_maximum_step() {
        // 36 km/h are 10 m each second.
        for (gap, expected) in [(MAX_STEP_MS, 0.1), (MAX_STEP_MS + 1, 0.0)] {
            assert_close(distance(&[(START, 36.0), (START + gap, 36.0)]), expected);
        }
    }

    #[test]
    fn given_fewer_than_two_readings_when_distance_then_is_zero() {
        assert_close(distance(&[]), 0.0);
        assert_close(distance(&[(START, 90.0)]), 0.0);
    }

    /// A segment at a constant speed, with a reading each second.
    fn segment(started_at: i64, seconds: i64, speed: f64) -> SegmentReadings {
        SegmentReadings {
            started_at,
            ended_at: started_at + seconds * 1000,
            speeds: (0..=seconds)
                .map(|second| (started_at + second * 1000, speed))
                .collect(),
        }
    }

    #[test]
    fn given_a_trip_with_a_stop_when_summarize_then_the_stop_does_not_count() {
        let after_stop: i64 = START + 60 * 60 * 1000;
        let summary: TripSummary =
            TripSummary::new(&[segment(START, 600, 60.0), segment(after_stop, 1200, 90.0)]);

        assert_close(summary.distance_km, 40.0);
        assert_eq!(summary.duration_ms, 30 * 60 * 1000);
        assert_close(
            summary.average_speed.expect("the trip has a duration"),
            80.0,
        );
        assert_eq!(summary.maximum_speed, Some(90.0));
    }

    #[test]
    fn given_a_single_reading_when_summarize_then_there_is_no_average_speed() {
        let summary: TripSummary = TripSummary::new(&[segment(START, 0, 50.0)]);

        assert_eq!(summary.duration_ms, 0);
        assert_eq!(summary.average_speed, None);
        assert_eq!(summary.maximum_speed, Some(50.0));
    }

    #[test]
    fn given_no_speeds_when_summarize_then_there_is_no_maximum_speed() {
        let summary: TripSummary = TripSummary::new(&[SegmentReadings {
            started_at: START,
            ended_at: START + 1000,
            speeds: Vec::new(),
        }]);

        assert_close(summary.distance_km, 0.0);
        assert_eq!(summary.duration_ms, 1000);
        assert_eq!(summary.maximum_speed, None);
    }
}
