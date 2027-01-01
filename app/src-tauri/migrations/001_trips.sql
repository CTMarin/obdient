BEGIN;

CREATE TABLE trips (
    id INTEGER PRIMARY KEY
);

CREATE TABLE segments (
    id INTEGER PRIMARY KEY,
    trip_id INTEGER NOT NULL REFERENCES trips (id),
    board_address TEXT NOT NULL
);

CREATE TABLE readings (
    segment_id INTEGER NOT NULL REFERENCES segments (id),
    -- Milliseconds since 1970, in UTC.
    received_at INTEGER NOT NULL,
    -- The IDs of docs/wire-format.md.
    value_id INTEGER NOT NULL,
    value REAL NOT NULL
);

CREATE INDEX readings_by_segment ON readings (segment_id, received_at);

PRAGMA user_version = 1;

COMMIT;
