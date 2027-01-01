use std::path::Path;

use obdient::{pid::Pid, wire_format::value_id};
use rusqlite::{Connection, OptionalExtension, Transaction};

const CREATE_TRIPS: &str = include_str!("../migrations/001_trips.sql");
/// A longer time without readings starts a new trip.
const MAX_GAP_MS: i64 = 5 * 60 * 1000;

/// The saved trips. A trip has one or more segments, and each reading belongs to a segment.
pub struct History {
    database: Connection,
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
        Ok(Self { database })
    }

    /// Saves the readings of one message. Starts a new trip if the last one has ended.
    pub fn save(
        &mut self,
        board_address: &str,
        values: &[(Pid, f32)],
        received_at: i64,
    ) -> rusqlite::Result<()> {
        if values.is_empty() {
            return Ok(());
        }

        let current_segment: Option<i64> = self.current_segment(board_address, received_at)?;
        let transaction: Transaction = self.database.transaction()?;

        let segment_id: i64 = match current_segment {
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

        transaction.commit()
    }

    /// The last segment, if a reading of this board and time still belongs to it.
    fn current_segment(
        &self,
        board_address: &str,
        received_at: i64,
    ) -> rusqlite::Result<Option<i64>> {
        let last_segment: Option<(i64, String, i64)> = self
            .database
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
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;

        let Some((id, last_board, last_received_at)) = last_segment else {
            return Ok(None);
        };

        if last_board == board_address && received_at - last_received_at <= MAX_GAP_MS {
            Ok(Some(id))
        } else {
            Ok(None)
        }
    }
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
}
