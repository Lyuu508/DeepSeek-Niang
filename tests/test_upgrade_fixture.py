"""Validate native upgrade fixtures independently of device and paid API access."""
from contextlib import closing
from pathlib import Path
import hashlib
import sqlite3
import tempfile
import unittest
import uuid

from test_build_policy import ROOT, module
from upgrade_database import SCHEMA, seed, verify


def create_fixture(path):
    with closing(sqlite3.connect(path)) as db:
        for number, migration in enumerate(sorted((ROOT / 'db/migrations').glob('*.sql')), 1):
            db.executescript(migration.read_text(encoding='utf-8'))
            db.execute('INSERT INTO schema_migrations(version,checksum) VALUES(?,?)',
                       (number, hashlib.sha256(migration.read_bytes()).hexdigest()))
            db.execute(f'PRAGMA user_version={number}')
        profile, device, chat = (str(uuid.uuid4()) for _ in range(3))
        db.execute('INSERT INTO local_profiles(id,display_name) VALUES(?,?)', (profile, 'Fixture'))
        db.execute("INSERT INTO devices(id,profile_id,name,trust_state) VALUES(?,?,?,'local')",
                   (device, profile, 'Fixture device'))
        db.execute('INSERT INTO local_clock(device_id) VALUES(?)', (device,))
        db.execute('INSERT INTO conversations(id,profile_id,title) VALUES(?,?,?)', (chat, profile, 'Fixture'))
        db.execute('''INSERT INTO personas(id,profile_id,name,main_conversation_id,is_builtin)
                      VALUES(?,?,?,?,1)''', (profile, profile, 'Fixture', chat))
        db.commit()


class UpgradeFixture(unittest.TestCase):
    def test_preservation_and_exclusive_offline_recovery(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / 'app.sqlite3'
            recovered = Path(directory) / 'recovered-01.sqlite3'
            create_fixture(source)
            snapshot = seed(source)
            verify(source, snapshot)
            restore = module('restore_snapshot')
            self.assertEqual(restore.recover(source, recovered), SCHEMA)
            verify(recovered, snapshot)
            with self.assertRaises(FileExistsError):
                restore.recover(source, recovered)
            verify(source, snapshot)
