import unittest

import basira


class VersionTest(unittest.TestCase):
    def test_version(self):
        self.assertEqual(basira.version(), "0.1.0")


if __name__ == "__main__":
    unittest.main()
