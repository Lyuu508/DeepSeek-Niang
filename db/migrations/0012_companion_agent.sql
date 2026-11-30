CREATE TABLE companion_reflections(
 persona_id TEXT PRIMARY KEY REFERENCES personas(id) ON DELETE CASCADE,
 last_checked_ms INTEGER NOT NULL CHECK(last_checked_ms>=0),
 source_message_id TEXT REFERENCES messages(id) ON DELETE SET NULL,
 linked_count INTEGER NOT NULL CHECK(linked_count BETWEEN 0 AND 16)
);

CREATE TABLE companion_deepseek_prices(
 model_id TEXT PRIMARY KEY CHECK(model_id IN ('deepseek-flash','deepseek-v4-pro')),
 currency TEXT NOT NULL CHECK(currency IN ('CNY','USD')),
 hit_micros_per_million INTEGER NOT NULL CHECK(hit_micros_per_million BETWEEN 0 AND 10000000000),
 miss_micros_per_million INTEGER NOT NULL CHECK(miss_micros_per_million BETWEEN 0 AND 10000000000),
 output_micros_per_million INTEGER NOT NULL CHECK(output_micros_per_million BETWEEN 0 AND 10000000000)
);

DROP TRIGGER IF EXISTS lan_api_usage_records_INSERT;
DROP TRIGGER IF EXISTS lan_api_usage_records_UPDATE;
DROP TRIGGER IF EXISTS lan_api_usage_records_DELETE;
ALTER TABLE api_usage_records ADD COLUMN activity TEXT NOT NULL DEFAULT '' CHECK(activity IN ('','diary','proactive','memory_tool'));
ALTER TABLE api_usage_records ADD COLUMN model_requests INTEGER NOT NULL DEFAULT 1 CHECK(model_requests BETWEEN 0 AND 8);
ALTER TABLE api_usage_records ADD COLUMN cache_hit_tokens INTEGER CHECK(cache_hit_tokens>=0);
ALTER TABLE api_usage_records ADD COLUMN cache_miss_tokens INTEGER CHECK(cache_miss_tokens>=0);
ALTER TABLE api_usage_records ADD COLUMN reasoning_tokens INTEGER CHECK(reasoning_tokens>=0);

CREATE TABLE companion_diary(
 id TEXT PRIMARY KEY,
 persona_id TEXT NOT NULL REFERENCES personas(id) ON DELETE CASCADE,
 author_device_id TEXT NOT NULL REFERENCES devices(id),
 source_kind TEXT NOT NULL CHECK(source_kind IN ('chat','tool','virtual')),
 source_id TEXT NOT NULL,
 source_label TEXT NOT NULL CHECK(length(source_label)<=260),
 created_at_ms INTEGER NOT NULL CHECK(created_at_ms>=0),
 updated_at_ms INTEGER NOT NULL CHECK(updated_at_ms>=created_at_ms),
 mood TEXT NOT NULL CHECK(length(mood)<=42),
 title TEXT NOT NULL CHECK(length(title)<=80),
 body TEXT NOT NULL CHECK(length(body)<=3000),
 virtual_interest TEXT NOT NULL DEFAULT '' CHECK(length(virtual_interest)<=60),
 related_ids_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(related_ids_json) AND json_type(related_ids_json)='array' AND json_array_length(related_ids_json)<=4),
 favorite INTEGER NOT NULL DEFAULT 0 CHECK(favorite IN (0,1)),
 allow_chat INTEGER NOT NULL DEFAULT 0 CHECK(allow_chat IN (0,1)),
 allow_proactive INTEGER NOT NULL DEFAULT 0 CHECK(allow_proactive IN (0,1)),
 sync_allowed INTEGER NOT NULL DEFAULT 0 CHECK(sync_allowed IN (0,1)),
 shared_at_ms INTEGER,
 deleted INTEGER NOT NULL DEFAULT 0 CHECK(deleted IN (0,1)),
 CHECK(deleted=0 OR (title='' AND body='' AND source_label='' AND virtual_interest='' AND related_ids_json='[]' AND allow_chat=0 AND allow_proactive=0)),
 UNIQUE(persona_id,source_kind,source_id)
);
CREATE INDEX companion_diary_time ON companion_diary(persona_id,deleted,created_at_ms DESC);
CREATE VIRTUAL TABLE companion_diary_fts USING fts5(title,body, tokenize='trigram');
CREATE TRIGGER diary_fts_insert AFTER INSERT ON companion_diary WHEN new.deleted=0 BEGIN
 INSERT INTO companion_diary_fts(rowid,title,body) VALUES(new.rowid,new.title,new.body);
END;
CREATE TRIGGER diary_fts_update AFTER UPDATE OF deleted,title,body ON companion_diary BEGIN
 DELETE FROM companion_diary_fts WHERE rowid=old.rowid;
 INSERT INTO companion_diary_fts(rowid,title,body) SELECT new.rowid,new.title,new.body WHERE new.deleted=0;
END;
CREATE TRIGGER diary_fts_delete AFTER DELETE ON companion_diary BEGIN
 DELETE FROM companion_diary_fts WHERE rowid=old.rowid;
END;

-- Diary deletion uses digest-only signed replacement events while the persona remains active.
CREATE TABLE lan_diary_erasure_queue(
 event_id TEXT PRIMARY KEY REFERENCES lan_events(id),
 persona_id TEXT NOT NULL,
 wire_sha256 TEXT NOT NULL CHECK(length(wire_sha256)=64)
);
CREATE TABLE companion_diary_requests(
 id TEXT PRIMARY KEY, persona_id TEXT NOT NULL REFERENCES personas(id) ON DELETE CASCADE,
 device_id TEXT NOT NULL REFERENCES devices(id), created_at_ms INTEGER NOT NULL CHECK(created_at_ms>=0)
);
CREATE INDEX companion_diary_request_time ON companion_diary_requests(persona_id,created_at_ms DESC);
CREATE TABLE companion_diary_attempts(
 id TEXT PRIMARY KEY, persona_id TEXT NOT NULL REFERENCES personas(id) ON DELETE CASCADE,
 request_id TEXT REFERENCES companion_diary_requests(id) ON DELETE SET NULL,
 started_at_ms INTEGER NOT NULL CHECK(started_at_ms>=0),
 reserved_tokens INTEGER NOT NULL CHECK(reserved_tokens>0),
 source_digest TEXT NOT NULL CHECK(length(source_digest)=64),
 outcome TEXT NOT NULL CHECK(outcome IN ('reserved','written','quiet','failed'))
);
CREATE INDEX companion_diary_attempt_time ON companion_diary_attempts(persona_id,started_at_ms DESC);

DROP TRIGGER IF EXISTS lan_companion_proactive_INSERT;
DROP TRIGGER IF EXISTS lan_companion_proactive_UPDATE;
DROP TRIGGER IF EXISTS lan_companion_proactive_DELETE;
DROP TRIGGER IF EXISTS companion_proactive_scope;
CREATE TABLE companion_proactive_v12(
 id TEXT PRIMARY KEY, persona_id TEXT NOT NULL REFERENCES personas(id),
 source_life_event_id TEXT REFERENCES companion_life_events(id),
 host_device_id TEXT NOT NULL REFERENCES devices(id), content TEXT NOT NULL,
 created_at_ms INTEGER NOT NULL CHECK(created_at_ms>=0), delivered_at_ms INTEGER,
 state TEXT NOT NULL CHECK(state IN ('candidate','delivered','dismissed')), message_id TEXT REFERENCES messages(id),
 source_memory_id TEXT REFERENCES memories(id), source_memory_revision TEXT REFERENCES sync_events(event_id),
 intent TEXT CHECK(intent IN ('recall','follow_up','continue_topic','reminder','share_interest','share_life','share_diary')),
 source_diary_id TEXT,
 CHECK((source_life_event_id IS NOT NULL)+(source_memory_id IS NOT NULL)+(source_diary_id IS NOT NULL)=1),
 CHECK((source_memory_id IS NOT NULL)=(source_memory_revision IS NOT NULL)),
 UNIQUE(persona_id,source_life_event_id), UNIQUE(persona_id,source_memory_id), UNIQUE(persona_id,source_diary_id)
);
INSERT INTO companion_proactive_v12(
 id,persona_id,source_life_event_id,host_device_id,content,created_at_ms,delivered_at_ms,state,message_id,source_memory_id,source_memory_revision,intent
) SELECT id,persona_id,source_life_event_id,host_device_id,content,created_at_ms,delivered_at_ms,state,message_id,source_memory_id,source_memory_revision,intent FROM companion_proactive;
DROP TABLE companion_proactive;
ALTER TABLE companion_proactive_v12 RENAME TO companion_proactive;
CREATE INDEX companion_share_ready ON companion_proactive(persona_id,host_device_id,state,created_at_ms);
CREATE TRIGGER companion_proactive_scope BEFORE INSERT ON companion_proactive BEGIN
 SELECT CASE WHEN new.source_life_event_id IS NOT NULL AND NOT EXISTS(
 SELECT 1 FROM companion_life_events WHERE id=new.source_life_event_id AND persona_id=new.persona_id AND host_device_id=new.host_device_id)
 THEN RAISE(ABORT,'proactive life evidence scope mismatch') END;
 SELECT CASE WHEN new.source_memory_id IS NOT NULL AND NOT EXISTS(
 SELECT 1 FROM memories m WHERE m.id=new.source_memory_id
 AND coalesce((SELECT canonical_id FROM persona_links WHERE alias_id=m.persona_id),m.persona_id)
 =coalesce((SELECT canonical_id FROM persona_links WHERE alias_id=new.persona_id),new.persona_id))
 THEN RAISE(ABORT,'proactive memory evidence scope mismatch') END;
END;
