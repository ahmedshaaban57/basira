"""Keeps short notes in one JSON file."""
import argparse
import json
from pathlib import Path

STORE = Path.home() / ".pocket-notes.json"


def read_notes():
    """Gives all notes, or none when there is no file yet."""
    return json.loads(STORE.read_text("utf-8")) if STORE.exists() else []


def add_note(text):
    notes = read_notes()
    notes.append(text)
    STORE.write_text(json.dumps(notes), "utf-8")


def main():
    parser = argparse.ArgumentParser(description="Keeps short notes")
    commands = parser.add_subparsers(dest="command", required=True)
    add = commands.add_parser("add", help="Keep a new note")
    add.add_argument("text")
    commands.add_parser("list", help="Show all notes")
    args = parser.parse_args()
    if args.command == "add":
        add_note(args.text)
    for number, note in enumerate(read_notes(), 1):
        print(number, note)


if __name__ == "__main__":
    main()
