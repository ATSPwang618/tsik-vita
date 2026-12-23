import tempfile
import unittest
from pathlib import Path

from vita_asset_pipeline.extract_tsukihime import (
    BASE_BUILD_ID, PROGRAM_ID, UPDATE_BUILD_ID, choose_programs, read_build_id,
)


def program(name, build, size):
    return {"file": name, "bytes": size, "content_type": "Program",
            "title_id": PROGRAM_ID, "build_id": build}


class ProgramSelectionTests(unittest.TestCase):
    def test_pairs_supported_base_and_update_by_build_id_not_nca_size(self):
        base = program("large-update.nca", BASE_BUILD_ID, 9_999)
        update = program("small-base.nca", UPDATE_BUILD_ID, 1)
        control = {"file": "control.nca", "content_type": "Control",
                   "title_id": PROGRAM_ID, "build_id": None}
        self.assertEqual(choose_programs([update, control, base]), (base, update))

    def test_rejects_wrong_title_id(self):
        record = program("wrong.nca", BASE_BUILD_ID, 10)
        record["title_id"] = "0100000000000000"
        with self.assertRaisesRegex(ValueError, "no TSUKIHIME Program NCA"):
            choose_programs([record])

    def test_rejects_unknown_base_build(self):
        with self.assertRaisesRegex(ValueError, "unsupported base program Build ID"):
            choose_programs([program("unknown.nca", "1111111111111111", 10)])

    def test_rejects_missing_update(self):
        with self.assertRaisesRegex(ValueError, "required update 65536 is missing"):
            choose_programs([program("base.nca", BASE_BUILD_ID, 10)])

    def test_rejects_duplicate_program_build_ids(self):
        with self.assertRaisesRegex(ValueError, "duplicate Program NCA Build ID"):
            choose_programs([program("base-a.nca", BASE_BUILD_ID, 10),
                             program("base-b.nca", BASE_BUILD_ID, 9)])

    def test_reads_nso_build_id_from_exefs(self):
        with tempfile.TemporaryDirectory() as tmp:
            main = Path(tmp) / "main"
            header = bytearray(0x60)
            header[:4] = b"NSO0"
            header[0x40:0x48] = bytes.fromhex(BASE_BUILD_ID)
            main.write_bytes(header)
            self.assertEqual(read_build_id(Path(tmp)), BASE_BUILD_ID)


if __name__ == "__main__":
    unittest.main()
