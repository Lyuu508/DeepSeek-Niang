#!/usr/bin/env python3
"""Verify a DeepSeek娘 SQLite snapshot and recover it to a new offline copy."""
import argparse
from contextlib import closing
import hashlib
import os
from pathlib import Path
import sqlite3

MIGRATIONS = Path(__file__).resolve().parents[1] / 'db' / 'migrations'


def verified_schema(database):
    assert database.execute('PRAGMA quick_check').fetchall() == [('ok',)], 'Database integrity check failed'
    assert not database.execute('PRAGMA foreign_key_check').fetchall(), 'Database has broken references'
    version, = database.execute('PRAGMA user_version').fetchone()
    migrations = sorted(MIGRATIONS.glob('*.sql'))
    assert 0 < version <= len(migrations), 'Database schema is not supported'
    expected = [(number, hashlib.sha256(path.read_bytes()).hexdigest())
                for number, path in enumerate(migrations[:version], 1)]
    history = database.execute('SELECT version,checksum FROM schema_migrations ORDER BY version').fetchall()
    assert history == expected, 'SQLite migration history does not match this application'
    return version


def recover(snapshot, destination):
    snapshot = snapshot.resolve(strict=True)
    assert snapshot.is_file(), 'Expected a SQLite snapshot file'
    assert not Path(str(snapshot) + '-wal').exists(), 'Snapshot still has a WAL file'
    with closing(sqlite3.connect(snapshot.as_uri() + '?mode=ro', uri=True)) as source:
        version = verified_schema(source)
        # Exclusive create prevents overwriting an existing app database or backup.
        descriptor = os.open(destination, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
        os.close(descriptor)
        try:
            with closing(sqlite3.connect(destination)) as copy:
                source.backup(copy)
                assert copy.execute('PRAGMA journal_mode=DELETE').fetchone() == ('delete',)
                assert verified_schema(copy) == version
        except BaseException:
            destination.unlink(missing_ok=True)
            raise
    return version


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('snapshot', type=Path)
    parser.add_argument('destination', type=Path)
    args = parser.parse_args()
    if not args.destination.name.startswith('recovered-') or args.destination.suffix != '.sqlite3':
        parser.error('Select a new offline file named recovered-*.sqlite3')
    print(f'Recovered a verified SQLite schema {recover(args.snapshot, args.destination)} copy.')
