"""Seed and verify a disposable app database while its native process is stopped."""
from contextlib import closing
import hashlib
import json
from pathlib import Path
import sqlite3
import sys
import time
import uuid

SCHEMA = len(list((Path(__file__).resolve().parents[1] / "db" / "migrations").glob("*.sql")))


def open_fixture(database):
    assert database.is_file(), 'Native app did not create its SQLite database'
    conn = sqlite3.connect(database)
    conn.execute('PRAGMA foreign_keys=ON')
    return conn


def integrity(conn):
    assert conn.execute('PRAGMA quick_check').fetchall() == [('ok',)]
    assert not conn.execute('PRAGMA foreign_key_check').fetchall()
    return conn.execute('PRAGMA user_version').fetchone()[0]


def seed(database):
    token = uuid.uuid4().hex[:10]
    label = f'Upgrade profile {token}'
    message, memory, diary = (str(uuid.uuid4()) for _ in range(3))
    now = time.time_ns() // 1_000_000
    with closing(open_fixture(database)) as conn:
        source_schema = integrity(conn)
        assert source_schema >= 12, 'Predecessor must contain the diary schema'
        with conn:
            persona, profile, chat = conn.execute(
                'SELECT id,profile_id,main_conversation_id FROM personas WHERE is_builtin=1'
            ).fetchone()
            device, = conn.execute(
                "SELECT id FROM devices WHERE profile_id=? AND trust_state='local'", (profile,)
            ).fetchone()
            conn.execute('UPDATE personas SET name=? WHERE id=?', (label, persona))
            sequence, = conn.execute(
                'SELECT coalesce(max(origin_seq),0) FROM sync_events WHERE origin_device_id=?',
                (device,)
            ).fetchone()
            clock, = conn.execute('SELECT coalesce(max(lamport),0) FROM sync_events').fetchone()

            def event(kind, record, content, offset):
                event_id = str(uuid.uuid4())
                payload = {'text' if kind == 'memory' else 'content': content}
                fields = (1, profile, event_id, device, sequence + offset, clock + offset,
                          kind, record, 'put', payload)
                checksum = hashlib.sha256(json.dumps(fields, separators=(',', ':')).encode()).hexdigest()
                body = json.dumps(dict(zip(
                    ('schema_version', 'profile_id', 'event_id', 'origin_device_id', 'origin_seq',
                     'lamport', 'entity', 'entity_id', 'operation', 'payload'), fields), checksum=checksum))
                conn.execute(
                    '''INSERT INTO sync_events(event_id,profile_id,origin_device_id,origin_seq,
                       lamport,schema_version,entity_type,entity_id,operation,checksum,envelope_json)
                       VALUES(?,?,?,?,?,1,?,?,'put',?,?)''',
                    (event_id, profile, device, sequence + offset, clock + offset,
                     kind, record, checksum, body)
                )
                return event_id

            text = f'Existing chat {token}'
            conn.execute(
                '''INSERT INTO messages(id,profile_id,conversation_id,role,content,origin_device_id,
                   created_lamport,source_event_id,created_at_ms)
                   VALUES(?,?,?,'user',?,?,?,?,?)''',
                (message, profile, chat, text, device, clock + 1,
                 event('message', message, text, 1), now)
            )
            text = f'Existing memory {token}'
            conn.execute(
                '''INSERT INTO memories(id,profile_id,persona_id,text,version_lamport,version_origin,
                   version_event_id) VALUES(?,?,?,?,?,?,?)''',
                (memory, profile, persona, text, clock + 2, device, event('memory', memory, text, 2))
            )
            conn.execute('''UPDATE local_clock
                SET lamport=max(lamport,?), origin_seq=max(origin_seq,?)
                WHERE device_id=?''', (clock + 2, sequence + 2, device))
            conn.execute(
                '''INSERT INTO companion_diary(id,persona_id,author_device_id,source_kind,source_id,
                   source_label,created_at_ms,updated_at_ms,mood,title,body)
                   VALUES(?,?,?,'chat',?,'Native upgrade fixture',?,?,'neutral',?,?)''',
                (diary, persona, device, message, now, now,
                 f'Existing diary {token}', 'Synthetic test record for the installed native app.')
            )
        integrity(conn)
        # The app is stopped. Fixture transfer needs a complete single file.
        assert conn.execute('PRAGMA journal_mode=DELETE').fetchone() == ('delete',)
    return {'token': token, 'persona': persona, 'profile': profile, 'device': device,
            'message': message, 'memory': memory, 'diary': diary, 'schema_before': source_schema}


def verify(database, record):
    with closing(open_fixture(database)) as conn:
        destination_schema = integrity(conn)
        assert destination_schema == SCHEMA, (destination_schema, SCHEMA)
        assert destination_schema >= record['schema_before']
        label = record['token']
        assert conn.execute('SELECT profile_id,name FROM personas WHERE id=?',
                            (record['persona'],)).fetchone() == (record['profile'], f'Upgrade profile {label}')
        assert conn.execute("SELECT profile_id,trust_state FROM devices WHERE id=?",
                            (record['device'],)).fetchone() == (record['profile'], 'local')
        assert conn.execute('SELECT content FROM messages WHERE id=? AND is_deleted=0',
                            (record['message'],)).fetchone() == (f'Existing chat {label}',)
        assert conn.execute('SELECT persona_id,text FROM memories WHERE id=? AND is_deleted=0',
                            (record['memory'],)).fetchone() == (record['persona'], f'Existing memory {label}')
        assert conn.execute('SELECT persona_id,source_id,title FROM companion_diary WHERE id=? AND deleted=0',
                            (record['diary'],)).fetchone() == (
                                record['persona'], record['message'], f'Existing diary {label}')
    return destination_schema


if __name__ == '__main__':
    mode, database, record = sys.argv[1:]
    database, record = Path(database), Path(record)
    if mode == 'seed':
        record.write_text(json.dumps(seed(database)), encoding='utf-8')
    elif mode == 'verify':
        print(verify(database, json.loads(record.read_text(encoding='utf-8'))))
    else:
        raise SystemExit('Expected seed or verify')
