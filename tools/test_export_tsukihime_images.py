import importlib.util
import io
from pathlib import Path
import struct
import tempfile
import unittest

from PIL import Image

spec=importlib.util.spec_from_file_location('image_export',Path(__file__).with_name('export-tsukihime-images.py'))
export=importlib.util.module_from_spec(spec)
spec.loader.exec_module(export)


class ExportTests(unittest.TestCase):
    def test_language_filename_extension_is_not_part_of_identity(self):
        self.assertEqual(export.language_slots('IMG1699.NXGZ',None,{'IMG1699'},2),2)
        self.assertEqual(export.language_slots('IMG1699_variant.NXZ',None,{'IMG1699'},2),2)
        self.assertEqual(export.language_slots('IMG1699.NXGZ','member',{'IMG1699'},2),1)
        self.assertEqual(export.language_slots('IMG1700.NXGZ',None,{'IMG1699'},2),1)

    def test_portable_names_cannot_escape_or_use_windows_device_names(self):
        for name in ('../../CON.png','NUL.png','a\\b.png','a:b?.png','..','aux.test.png'):
            stem=export.safe_stem(name)
            self.assertTrue(stem and '/' not in stem and '\\' not in stem and ':' not in stem)
            self.assertNotIn(stem.upper(),('CON','NUL','AUX','.','..'))

    def test_png_payload_and_transparent_rgb_round_trip_unchanged(self):
        image=Image.new('RGBA',(2,1));image.putdata([(123,45,67,0),(8,7,6,127)])
        buffer=io.BytesIO();image.save(buffer,format='PNG');png=buffer.getvalue()
        raw=b'KIMG'+struct.pack('<7I',1,1920,1080,2,1,7,len(png))+png
        _,raw,info=next(export.members(raw))
        with tempfile.TemporaryDirectory() as t:
            out=Path(t);(out/'parts').mkdir()
            row=export.export_image(('parts','credits',raw,info,{'index':0}),out,None)
            self.assertEqual((out/row['path']).read_bytes(),png)
            self.assertEqual(row['logical'],[1920,1080])
            self.assertEqual(row['rgba_sha256'],export.digest(image.tobytes()))
            with self.assertRaises(ValueError):
                export.export_image(('parts','credits',raw,info,{'index':0}),out,None)

    def test_atlas_zero_sector_padding_is_allowed_but_nonzero_tail_rejected(self):
        buffer=io.BytesIO();Image.new('RGBA',(1,1)).save(buffer,format='PNG');png=buffer.getvalue()
        image=b'KIMG'+struct.pack('<7I',1,1,1,1,1,7,len(png))+png
        atlas=b'KATL'+struct.pack('<II',1,1)+struct.pack('<II',3,len(image))+b'foo'+image
        padded=atlas+b'\0'*(-len(atlas)%2048)
        self.assertEqual(next(export.members(padded))[0],'foo')
        with self.assertRaises(ValueError):list(export.members(padded[:-1]+b'!'))

    def test_archive_range_overflow_fails_before_read(self):
        with tempfile.TemporaryDirectory() as t:
            p=Path(t);(p/'parts.mrg').write_bytes(b'\0'*2048)
            (p/'parts.hed').write_bytes(struct.pack('<IHH',1,1,1)+struct.pack('<IHH',0xffffffff,0,0))
            with self.assertRaises(ValueError):list(export.entries(p,'parts'))


if __name__=='__main__':unittest.main()
