use std::path::Path;

use obdient::{pid::Pid, wire_format::value_id};
use rusqlite::{Connection, OptionalExtension, Statement, Transaction};

use crate::trip::{SegmentReadings, Trip, TripSummary};

const CREATE_TRIPS: &str = include_str!("../migrations/001_trips.sql");
/// A longer time without readings starts a new trip.
const MAX_GAP_MS: i64 = 5 * 60 * 1000;
/// A trip that ended longer ago can't be continued.
const MAX_STOP_MS: i64 = 3 * 60 * 60 * 1000;

/// The segment that the readings are being saved to.
struct Segment {
    id: i64,
    board_address: String,
    last_received_at: i64,
}

impl Segment {
    fn accepts(&self, board_address: &str, received_at: i64) -> bool {
        self.board_address == board_address && received_at - self.last_received_at <= MAX_GAP_MS
    }
}

/// The saved trips. A trip has one or more segments, and each reading belongs to a segment.
pub struct History {
    database: Connection,
    /// Without one, the next reading starts a new trip.
    current_segment: Option<Segment>,
}

impl History {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    fn prepare(database: Connection) -> rusqlite::Result<Self> {
        database.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version == 0 {
            database.execute_batch(CREATE_TRIPS)?;
        }
        let current_segment: Option<Segment> = last_segment(&database)?;
        Ok(Self {
            database,
            current_segment,
        })
    }

    /// Saves the readings of one message. Starts a new trip if the last one has ended.
    /// Returns whether it has started one.
    pub fn save(
        &mut self,
        board_address: &str,
        values: &[(Pid, f32)],
        received_at: i64,
    ) -> rusqlite::Result<bool> {
        if values.is_empty() {
            return Ok(false);
        }

        let current_segment_id: Option<i64> = self
            .current_segment
            .as_ref()
            .filter(|segment| segment.accepts(board_address, received_at))
            .map(|segment| segment.id);

        let transaction: Transaction = self.database.transaction()?;

        let segment_id: i64 = match current_segment_id {
            Some(id) => id,
            None => {
                transaction.execute("INSERT INTO trips DEFAULT VALUES", [])?;
                let trip_id: i64 = transaction.last_insert_rowid();
                transaction.execute(
                    "INSERT INTO segments (trip_id, board_address) VALUES (?1, ?2)",
                    (trip_id, board_address),
                )?;
                transaction.last_insert_rowid()
            }
        };

        for &(pid, value) in values {
            transaction.execute(
                "INSERT INTO readings (segment_id, received_at, value_id, value) VALUES (?1, ?2, ?3, ?4)",
                (segment_id, received_at, value_id(pid), value)
            )?;
        }

        transaction.commit()?;
        self.current_segment = Some(Segment {
            id: segment_id,
            board_address: board_address.to_string(),
            last_received_at: received_at,
        });
        Ok(current_segment_id.is_none())
    }

    /// Joins the current trip to the previous one, for example after a stop to eat.
    pub fn continue_previous_trip(&mut self) -> rusqlite::Result<()> {
        let Some((current_trip, previous_trip)) = self.trips_to_join()? else {
            return Ok(());
        };

        let transaction: Transaction = self.database.transaction()?;
        transaction.execute(
            "UPDATE segments SET trip_id = ?1 WHERE trip_id = ?2",
            (previous_trip, current_trip),
        )?;
        transaction.execute("DELETE FROM trips WHERE id = ?1", [current_trip])?;
        transaction.commit()
    }

    /// All the trips, the newest first.
    pub fn trips(&self) -> rusqlite::Result<Vec<Trip>> {
        let mut statement: Statement = self
            .database
            .prepare("SELECT id FROM trips ORDER BY id DESC")?;
        let ids: Vec<i64> = statement
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;

        let mut trips: Vec<Trip> = Vec::new();
        for id in ids {
            let segments: Vec<SegmentReadings> = trip_segments(&self.database, id)?;
            let Some(first_segment) = segments.first() else {
                continue;
            };
            trips.push(Trip {
                id,
                started_at: first_segment.started_at,
                summary: TripSummary::new(&segments),
            });
        }
        Ok(trips)
    }

    /// The next reading starts a new trip. What was recorded stays in the previous one.
    pub fn restart_trip(&mut self) {
        self.current_segment = None;
    }

    /// Whether the current trip can be joined to the previous one.
    pub fn can_continue_trip(&self) -> rusqlite::Result<bool> {
        Ok(self.trips_to_join()?.is_some())
    }

    /// The current trip and the previous one, if the current one can be joined to it.
    fn trips_to_join(&self) -> rusqlite::Result<Option<(i64, i64)>> {
        let Some(segment) = &self.current_segment else {
            return Ok(None);
        };
        let (current_trip, previous_trip): (i64, Option<i64>) = self.database.query_row(
            "SELECT trip_id, (SELECT max(id) FROM trips WHERE id < trip_id)
             FROM segments
             WHERE id = ?1",
            [segment.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let Some(previous_trip) = previous_trip else {
            return Ok(None);
        };

        let (current_board, current_start, _) = trip_span(&self.database, current_trip)?;
        let (previous_board, _, previous_end) = trip_span(&self.database, previous_trip)?;

        if current_board == previous_board && current_start - previous_end <= MAX_STOP_MS {
            Ok(Some((current_trip, previous_trip)))
        } else {
            Ok(None)
        }
    }
}

/// The app may have closed in the middle of a trip, so the last segment can go on.
fn last_segment(database: &Connection) -> rusqlite::Result<Option<Segment>> {
    database
        .query_row(
            "SELECT id, board_address, (
                SELECT max(received_at)
                FROM readings
                WHERE segment_id = segments.id
            )
            FROM segments
            ORDER BY id DESC
            LIMIT 1",
            [],
            |row| {
                Ok(Segment {
                    id: row.get(0)?,
                    board_address: row.get(1)?,
                    last_received_at: row.get(2)?,
                })
            },
        )
        .optional()
}

/// The board of a trip, and the times of its first and last readings.
fn trip_span(database: &Connection, trip_id: i64) -> rusqlite::Result<(String, i64, i64)> {
    database.query_row(
        "SELECT board_address, min(received_at), max(received_at)
         FROM segments
         JOIN readings ON readings.segment_id = segments.id
         WHERE trip_id = ?1
         GROUP BY board_address",
        [trip_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
}

/// The time and the speed of each reading of a segment, in order.
fn segment_speeds(database: &Connection, segment_id: i64) -> rusqlite::Result<Vec<(i64, f64)>> {
    let mut statement: Statement = database.prepare(
        "SELECT received_at, value
        FROM readings
        WHERE segment_id = ?1 AND value_id = ?2
        ORDER BY received_at",
    )?;
    let rows = statement.query_map((segment_id, value_id(Pid::VehicleSpeed)), |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    rows.collect()
}

fn trip_segments(database: &Connection, trip_id: i64) -> rusqlite::Result<Vec<SegmentReadings>> {
    let mut statement: Statement = database.prepare(
        "SELECT id,
                (SELECT min(received_at) FROM readings WHERE segment_id = segments.id),
                (SELECT max(received_at) FROM readings WHERE segment_id = segments.id)
         FROM segments
         WHERE trip_id = ?1
         ORDER BY id",
    )?;
    let rows = statement.query_map([trip_id], |row| {
        Ok(SegmentReadings {
            started_at: row.get(1)?,
            ended_at: row.get(2)?,
            speeds: segment_speeds(database, row.get(0)?)?,
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_history() -> History {
        let database: Connection = Connection::open_in_memory().expect("SQLite opens in memory");
        History::prepare(database).expect("the tables are created")
    }

    fn count_trips(history: &History) -> i64 {
        history
            .database
            .query_row("SELECT count(*) FROM trips", [], |row| row.get(0))
            .expect("the trips are counted")
    }

    #[test]
    fn given_a_database_with_trips_when_prepare_again_then_keeps_them() {
        let history: History = new_history();
        history
            .database
            .execute("INSERT INTO trips DEFAULT VALUES", [])
            .expect("the trip is saved");

        let reopened: History =
            History::prepare(history.database).expect("the tables aren't created again");

        assert_eq!(count_trips(&reopened), 1);
    }

    #[test]
    fn given_a_trip_that_does_not_exist_when_insert_segment_then_fails() {
        let result: rusqlite::Result<usize> = new_history().database.execute(
            "INSERT INTO segments (trip_id, board_address) VALUES (99, 'board')",
            [],
        );

        assert!(result.is_err());
    }

    const START: i64 = 1_767_000_000_000;
    const BOARD: &str = "board";

    fn save_speed(history: &mut History, board_address: &str, received_at: i64) {
        history
            .save(board_address, &[(Pid::VehicleSpeed, 50.0)], received_at)
            .expect("the reading is saved");
    }

    /// The trip, the segment and the time of each reading.
    fn saved_readings(history: &History) -> Vec<(i64, i64, i64)> {
        history
            .database
            .prepare(
                "SELECT trip_id, segment_id, received_at
                 FROM readings
                 JOIN segments ON segments.id = readings.segment_id
                 ORDER BY received_at",
            )
            .expect("the query is valid")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("the readings are read")
            .collect::<rusqlite::Result<_>>()
            .expect("the rows have the right types")
    }

    #[test]
    fn given_a_gap_when_save_then_starts_a_trip_only_if_it_is_longer_than_the_maximum() {
        let cases: [(i64, (i64, i64)); 4] = [
            (1000, (1, 1)),
            (MAX_GAP_MS, (1, 1)),
            (MAX_GAP_MS + 1, (2, 2)),
            // The clock of the phone went back.
            (-1000, (1, 1)),
        ];

        for (gap, (trip, segment)) in cases {
            let mut history: History = new_history();
            save_speed(&mut history, BOARD, START);
            save_speed(&mut history, BOARD, START + gap);

            assert!(
                saved_readings(&history).contains(&(trip, segment, START + gap)),
                "{gap}"
            );
        }
    }

    #[test]
    fn given_a_long_trip_when_save_then_measures_the_gap_from_the_last_reading() {
        let mut history: History = new_history();
        for minute in [0, 4, 8, 12] {
            save_speed(&mut history, BOARD, START + minute * 60 * 1000);
        }

        assert_eq!(count_trips(&history), 1);
    }

    #[test]
    fn given_another_board_when_save_then_starts_a_trip() {
        let mut history: History = new_history();
        save_speed(&mut history, BOARD, START);
        save_speed(&mut history, "another board", START + 1000);

        assert_eq!(
            saved_readings(&history),
            [(1, 1, START), (2, 2, START + 1000)]
        );
    }

    #[test]
    fn given_a_message_without_values_when_save_then_does_not_start_a_trip() {
        let mut history: History = new_history();
        history
            .save(BOARD, &[], START)
            .expect("there is nothing to save");

        assert_eq!(count_trips(&history), 0);
    }

    #[test]
    fn given_several_values_when_save_then_keeps_each_one_with_its_id() {
        let mut history: History = new_history();
        history
            .save(
                BOARD,
                &[(Pid::EngineSpeed, 2140.0), (Pid::ThrottlePosition, 12.5)],
                START,
            )
            .expect("the readings are saved");

        let values: Vec<(i64, f64)> = history
            .database
            .prepare("SELECT value_id, value FROM readings ORDER BY value_id")
            .expect("the query is valid")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("the readings are read")
            .collect::<rusqlite::Result<_>>()
            .expect("the rows have the right types");

        assert_eq!(values, [(1, 2140.0), (4, 12.5)]);
    }

    #[test]
    fn given_a_restart_when_save_then_only_the_next_reading_starts_a_trip() {
        let mut history: History = new_history();
        save_speed(&mut history, BOARD, START);
        history.restart_trip();
        save_speed(&mut history, BOARD, START + 1000);
        save_speed(&mut history, BOARD, START + 2000);

        assert_eq!(
            saved_readings(&history),
            [(1, 1, START), (2, 2, START + 1000), (2, 2, START + 2000)]
        );
    }

    #[test]
    fn given_a_restart_without_readings_when_restart_again_then_there_are_no_empty_trips() {
        let mut history: History = new_history();
        history.restart_trip();
        history.restart_trip();

        assert_eq!(count_trips(&history), 0);
    }

    #[test]
    fn given_the_app_closed_during_a_trip_when_save_then_goes_on_with_it_within_the_maximum_gap() {
        for (gap, expected_trips) in [(MAX_GAP_MS, 1), (MAX_GAP_MS + 1, 2)] {
            let mut history: History = new_history();
            save_speed(&mut history, BOARD, START);

            let mut reopened: History =
                History::prepare(history.database).expect("the database opens again");
            save_speed(&mut reopened, BOARD, START + gap);

            assert_eq!(count_trips(&reopened), expected_trips, "{gap}");
        }
    }

    fn continue_trip(history: &mut History) {
        history
            .continue_previous_trip()
            .expect("the trips are joined");
    }

    #[test]
    fn given_a_stop_when_continue_then_the_next_readings_also_go_to_the_previous_trip() {
        let after_stop: i64 = START + 45 * 60 * 1000;
        let mut history: History = new_history();
        save_speed(&mut history, BOARD, START);
        save_speed(&mut history, BOARD, after_stop);
        continue_trip(&mut history);
        save_speed(&mut history, BOARD, after_stop + 1000);

        assert_eq!(
            saved_readings(&history),
            [(1, 1, START), (1, 2, after_stop), (1, 2, after_stop + 1000)]
        );
        assert_eq!(count_trips(&history), 1);
    }

    #[test]
    fn given_a_stop_when_continue_then_joins_only_up_to_the_maximum_stop() {
        for (stop, expected_trips) in [(MAX_STOP_MS, 1), (MAX_STOP_MS + 1, 2)] {
            let mut history: History = new_history();
            save_speed(&mut history, BOARD, START);
            save_speed(&mut history, BOARD, START + stop);
            continue_trip(&mut history);

            assert_eq!(count_trips(&history), expected_trips, "{stop}");
        }
    }

    #[test]
    fn given_a_previous_trip_of_another_board_when_continue_then_does_not_join_them() {
        let mut history: History = new_history();
        save_speed(&mut history, "another board", START);
        save_speed(&mut history, BOARD, START + 1000);
        continue_trip(&mut history);

        assert_eq!(count_trips(&history), 2);
    }

    #[test]
    fn given_nothing_to_join_when_continue_then_changes_nothing() {
        let mut history: History = new_history();
        continue_trip(&mut history);
        assert_eq!(count_trips(&history), 0);

        save_speed(&mut history, BOARD, START);
        continue_trip(&mut history);
        assert_eq!(saved_readings(&history), [(1, 1, START)]);
    }

    #[test]
    fn given_several_restarts_when_continue_each_time_then_everything_is_one_trip() {
        let mut history: History = new_history();
        save_speed(&mut history, BOARD, START);
        for second in [1, 2] {
            history.restart_trip();
            save_speed(&mut history, BOARD, START + second * 1000);
            continue_trip(&mut history);
        }

        assert_eq!(
            saved_readings(&history),
            [(1, 1, START), (1, 2, START + 1000), (1, 3, START + 2000)]
        );
        assert_eq!(count_trips(&history), 1);
    }

    #[test]
    fn given_a_trip_with_a_stop_when_read_its_segments_then_has_the_times_and_speeds_of_each() {
        let after_stop: i64 = START + 45 * 60 * 1000;
        let mut history: History = new_history();
        save_speed(&mut history, BOARD, START);
        history
            .save(BOARD, &[(Pid::EngineSpeed, 2140.0)], START + 1000)
            .expect("the reading is saved");
        save_speed(&mut history, BOARD, after_stop);
        continue_trip(&mut history);
        history.restart_trip();
        save_speed(&mut history, BOARD, after_stop + 1000);

        let segments: Vec<SegmentReadings> =
            trip_segments(&history.database, 1).expect("the segments are read");

        let spans: Vec<(i64, i64)> = segments
            .iter()
            .map(|segment| (segment.started_at, segment.ended_at))
            .collect();
        assert_eq!(spans, [(START, START + 1000), (after_stop, after_stop)]);
        assert_eq!(segments[0].speeds, [(START, 50.0)]);
        assert_eq!(segments[1].speeds, [(after_stop, 50.0)]);
    }

    #[test]
    fn given_readings_out_of_order_when_read_the_speeds_then_are_sorted_by_time() {
        let mut history: History = new_history();
        for received_at in [START, START + 2000, START + 1000] {
            save_speed(&mut history, BOARD, received_at);
        }

        let times: Vec<i64> = segment_speeds(&history.database, 1)
            .expect("the speeds are read")
            .into_iter()
            .map(|(received_at, _)| received_at)
            .collect();

        assert_eq!(times, [START, START + 1000, START + 2000]);
    }

    #[test]
    fn given_several_trips_when_list_them_then_the_newest_is_first_with_its_summary() {
        let second_start: i64 = START + MAX_STOP_MS;
        let mut history: History = new_history();
        for second in 0..=10 {
            save_speed(&mut history, BOARD, START + second * 1000);
        }
        save_speed(&mut history, BOARD, second_start);

        let trips: Vec<Trip> = history.trips().expect("the trips are read");

        let starts: Vec<(i64, i64, i64)> = trips
            .iter()
            .map(|trip| (trip.id, trip.started_at, trip.summary.duration_ms))
            .collect();
        assert_eq!(starts, [(2, second_start, 0), (1, START, 10_000)]);
        assert_eq!(trips[1].summary.maximum_speed, Some(50.0));
    }

    #[test]
    fn given_no_trips_when_list_them_then_is_empty() {
        assert_eq!(new_history().trips().expect("the trips are read"), []);
    }

    #[test]
    fn given_readings_when_save_then_tells_if_a_trip_has_started() {
        let mut history: History = new_history();
        let mut save = |values: &[(Pid, f32)], received_at: i64| {
            history
                .save(BOARD, values, received_at)
                .expect("the message is saved")
        };
        let values: [(Pid, f32); 1] = [(Pid::VehicleSpeed, 50.0)];

        assert!(!save(&[], START));
        assert!(save(&values, START));
        assert!(!save(&values, START + 1000));
        assert!(save(&values, START + 1000 + MAX_GAP_MS + 1));
    }
}
