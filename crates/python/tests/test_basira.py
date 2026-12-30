"""Tests of the Python package."""
import tempfile
import unittest
from pathlib import Path

import basira


class BasiraTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        self.config = self.write("empty.toml", "")

    def write(self, name, text):
        path = self.dir / name
        path.write_text(text, encoding="utf-8")
        return path

    def test_version(self):
        self.assertEqual(basira.version(), "0.1.0")

    def test_analyze_file_returns_a_dictionary(self):
        path = self.write("عينة.txt", "http://example.com/page")
        self.write("rule.yar", "rule Found { condition: true }")
        options = {"tools": False, "config": self.config, "rules": [self.dir]}
        for given in (path, str(path)):
            report = basira.analyze_file(given, options)
            self.assertEqual(report["schema_version"], "basira.report/1")
            self.assertEqual(report["file"]["name"], "عينة.txt")
            self.assertEqual(report["strings"]["counts"]["url"], 1)
            self.assertEqual(report["yara"]["matches"][0]["rule"], "Found")
            self.assertEqual(report["tools"], [])

    def test_tlsh_distance(self):
        path = self.write("long.txt", "".join(f"line {i} of the text\n" for i in range(300)))
        tlsh = basira.analyze_file(path, {"tools": False, "config": self.config})["hashes"]["tlsh"]
        self.assertEqual(basira.tlsh_distance(tlsh, tlsh), 0)
        with self.assertRaisesRegex(ValueError, "TLSH"):
            basira.tlsh_distance(tlsh, "nothing")

    def test_blueprint_and_compare_work_on_a_folder(self):
        app = self.dir / "app"
        app.mkdir()
        (app / "main.js").write_text("autoUpdater.checkForUpdates()", encoding="utf-8")
        options = {"tools": False, "config": self.config}
        made = basira.blueprint(app, {**options, "about": "It keeps my notes"})
        self.assertIn("auto_update", [f["id"] for f in made["features"]])
        self.assertIn("It keeps my notes", made["prompt"])
        same = basira.compare(app, str(app), options)
        self.assertEqual(same["schema_version"], "basira.compare/1")
        with self.assertRaises(FileNotFoundError):
            basira.blueprint(self.dir / "gone", options)

    def test_problems_raise_the_right_errors(self):
        options = {"tools": False, "config": self.config}
        with self.assertRaises(FileNotFoundError):
            basira.analyze_file(self.dir / "missing.bin", options)
        with self.assertRaises(OSError):
            basira.analyze_file(self.dir, options)
        with self.assertRaisesRegex(ValueError, "depe"):
            basira.analyze_file(self.config, {"depe": True})
        with self.assertRaises(ValueError):
            basira.analyze_file(self.config, {"config": self.dir / "gone.toml"})

    def test_tool_status_lists_every_tool(self):
        # Named but missing, so no real program starts.
        names = ["diec_path", "capa_path", "floss_path", "rea_path", "kuna_path"]
        text = "[tools]\n" + "".join(f"{name} = 'Z:\\gone.exe'\n" for name in names)
        tools = basira.tool_status({"config": self.write("gone.toml", text)})
        self.assertEqual([t["tool"] for t in tools], ["die", "capa", "floss", "rea", "kuna"])
        self.assertEqual({t["status"] for t in tools}, {"not_installed"})


if __name__ == "__main__":
    unittest.main()
