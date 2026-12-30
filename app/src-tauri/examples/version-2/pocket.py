"""Keeps short notes in a SQLite database."""
import argparse
import os

import store
from rich.console import Console
from rich.table import Table


def show(notes):
    table = Table("Number", "Note")
    for number, text in notes:
        table.add_row(str(number), text)
    Console().print(table)


def main():
    parser = argparse.ArgumentParser(description="Keeps short notes")
    commands = parser.add_subparsers(dest="command", required=True)
    add = commands.add_parser("add", help="Keep a new note")
    add.add_argument("text")
    commands.add_parser("list", help="Show all notes")
    find = commands.add_parser("find", help="Show the notes that hold a word")
    find.add_argument("word")
    commands.add_parser("send", help="Copy all notes to your own server")
    args = parser.parse_args()
    if args.command == "add":
        store.add_note(args.text)
    elif args.command == "send":
        store.send(os.environ["POCKET_SERVER"])
    show(store.find_notes(getattr(args, "word", "")))


if __name__ == "__main__":
    main()
