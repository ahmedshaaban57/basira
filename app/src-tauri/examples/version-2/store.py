"""Where the notes are kept."""
import sqlite3
from pathlib import Path

import requests

DATABASE = Path.home() / ".pocket-notes.db"


def connect():
    db = sqlite3.connect(DATABASE)
    db.execute("CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY, text TEXT)")
    return db


def add_note(text):
    with connect() as db:
        db.execute("INSERT INTO notes (text) VALUES (?)", (text,))


def find_notes(word):
    """Gives the notes that hold the word. An empty word finds all."""
    with connect() as db:
        rows = db.execute("SELECT id, text FROM notes WHERE text LIKE ?", (f"%{word}%",))
        return rows.fetchall()


def send(server):
    """Copies all notes to the user's own server."""
    requests.post(server, json=[text for _, text in find_notes("")], timeout=20)
