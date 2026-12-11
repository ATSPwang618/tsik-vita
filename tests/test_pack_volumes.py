import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from vita_asset_pipeline.pack_volumes import build, verify, names, HEADER


class PackVolumesTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.assets = self.root / 'assets'
        self.assets.mkdir()
        self.out = self.root / 'packed'
        contents = {'a.bin': b'a' * 100, 'fonts/b.otf': b'bbb', 'movie/c.mp4': b'cc'}
        rows = []
        for name, data in contents.items():
            path = self.assets / name
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(data)
            rows.append({'path': name, 'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()})
        (self.assets / 'vita-540p-assets.json').write_text(json.dumps({'files': rows}), encoding='utf-8')

    def test_deterministic_round_trip_no_overwrite(self):
        receipt = build(self.assets, self.out)
        self.assertEqual(verify(self.out, self.assets), receipt)
        self.assertEqual(len(receipt['volumes']), 3)
        self.assertEqual(receipt['files'], 4)
        other = self.root / 'other'
        self.assertEqual(build(self.assets, other), receipt)
        with self.assertRaises(FileExistsError):
            build(self.assets, self.out)

    def test_same_length_payload_corruption_and_truncation_rejected(self):
        build(self.assets, self.out)
        vol = self.out / names()[0]
        old = vol.read_bytes()
        vol.write_bytes(old[:-1] + bytes([old[-1] ^ 1]))
        with self.assertRaisesRegex(ValueError, 'SHA-256'):
            verify(self.out)
        vol.write_bytes(old[:-1])
        with self.assertRaisesRegex(ValueError, 'size'):
            verify(self.out)

    def test_bad_index_and_missing_volume_rejected(self):
        build(self.assets, self.out)
        vol = self.out / names()[1]
        old = bytearray(vol.read_bytes())
        old[HEADER.size] ^= 1
        vol.write_bytes(old)
        with self.assertRaisesRegex(ValueError, 'index'):
            verify(self.out)
        vol.unlink()
        with self.assertRaises(FileNotFoundError):
            verify(self.out)

    def test_bad_input_does_not_publish(self):
        (self.assets / 'a.bin').write_bytes(b'x' * 100)
        with self.assertRaisesRegex(ValueError, 'SHA-256'):
            build(self.assets, self.out)
        self.assertFalse(self.out.exists())


if __name__ == '__main__':
    unittest.main()
