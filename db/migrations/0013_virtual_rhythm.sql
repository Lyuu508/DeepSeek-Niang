-- A persisted clock for each authority, with separate virtual sleep episodes.
CREATE TABLE companion_rhythm(
 persona_id TEXT PRIMARY KEY REFERENCES personas(id) ON DELETE CASCADE,
 host_device_id TEXT NOT NULL REFERENCES devices(id),
 advanced_at_ms INTEGER NOT NULL CHECK(advanced_at_ms>=0),
 awake_since_ms INTEGER NOT NULL CHECK(awake_since_ms BETWEEN 0 AND advanced_at_ms),
 energy_milli INTEGER NOT NULL CHECK(energy_milli BETWEEN 0 AND 100000),
 sleep_debt_ms INTEGER NOT NULL CHECK(sleep_debt_ms BETWEEN 0 AND 86400000),
 zone_name TEXT NOT NULL CHECK(length(zone_name) BETWEEN 1 AND 80),
 zone_offset_minutes INTEGER NOT NULL CHECK(zone_offset_minutes BETWEEN -840 AND 840),
 next_decision_at_ms INTEGER NOT NULL DEFAULT 0 CHECK(next_decision_at_ms>=0)
);

CREATE TABLE companion_sleep(
 id TEXT PRIMARY KEY,
 persona_id TEXT NOT NULL REFERENCES personas(id) ON DELETE CASCADE,
 host_device_id TEXT NOT NULL REFERENCES devices(id),
 kind TEXT NOT NULL CHECK(kind IN ('night','nap')),
 started_at_ms INTEGER NOT NULL CHECK(started_at_ms>=0),
 expected_end_at_ms INTEGER NOT NULL CHECK(expected_end_at_ms>started_at_ms),
 ended_at_ms INTEGER CHECK(ended_at_ms>=started_at_ms),
 recorded_at_ms INTEGER NOT NULL CHECK(recorded_at_ms>=started_at_ms),
 end_reason TEXT CHECK(end_reason IN ('scheduled','inferred','disabled')),
 chat_interruption_at_ms INTEGER CHECK(chat_interruption_at_ms>=started_at_ms),
 CHECK((ended_at_ms IS NULL)=(end_reason IS NULL))
);
CREATE UNIQUE INDEX companion_sleep_active ON companion_sleep(persona_id) WHERE ended_at_ms IS NULL;
CREATE INDEX companion_sleep_time ON companion_sleep(persona_id,started_at_ms DESC);

ALTER TABLE companion_activities ADD COLUMN virtual_name TEXT NOT NULL DEFAULT ''
 CHECK(length(virtual_name)<=36);
ALTER TABLE companion_diary ADD COLUMN source_at_ms INTEGER CHECK(source_at_ms>=0);
ALTER TABLE companion_diary ADD COLUMN source_local_date TEXT CHECK(length(source_local_date)=10);
