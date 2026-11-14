"""Host contracts for same-size original-source reconstruction."""
import importlib.util, unittest
import numpy as np
from PIL import Image
from restore_tsukihime_quality import kimg
from vita_image_metadata import image_info

spec=importlib.util.spec_from_file_location('quality',__file__.replace('test_rebuild_tsukihime_quality.py','rebuild-tsukihime-quality.py'))
q=importlib.util.module_from_spec(spec);spec.loader.exec_module(q)

class Contracts(unittest.TestCase):
    def test_transparent_dxt_keeps_budget_alpha_and_error(self):
        y,x=np.indices((56,80));a=np.stack((x*3,y*4,(x+y)*2,(x*7+y*9)%256),axis=-1).astype('uint8')
        source=Image.fromarray(a);old=kimg(source.resize((33,25)),(80,56),9)
        result,report=q.improve_image(old,source)
        self.assertEqual(image_info(old),image_info(result))
        self.assertEqual(q.decode(old).getchannel('A').tobytes(),q.decode(result).getchannel('A').tobytes())
        self.assertLessEqual(report['rgb_sse_after'],report['rgb_sse_before'])
        self.assertLessEqual(report['visible_sse_after'],report['visible_sse_before'])
        before=old[96:];after=result[96:]
        self.assertEqual(np.frombuffer(before,'uint8').reshape(-1,16)[:,:8].tobytes(),np.frombuffer(after,'uint8').reshape(-1,16)[:,:8].tobytes())

    def test_opaque_dxt_keeps_implicit_alpha(self):
        a=np.random.default_rng(12).integers(0,256,(96,128,4),dtype=np.uint8);a[:,:,3]=255
        source=Image.fromarray(a);old=kimg(source.resize((96,64)),source.size,9)
        result,report=q.improve_image(old,source)
        self.assertEqual(image_info(old),image_info(result))
        self.assertEqual(q.decode(result).getchannel('A').getextrema(),(255,255))
        self.assertIn('rgb_sse_after',report)
        self.assertLessEqual(report['rgb_sse_after'],report['rgb_sse_before'])

    def test_language_slots_remain_separate(self):
        source=Image.new('RGBA',(20,80));colours=['red','green','blue','yellow']
        for i,c in enumerate(colours):source.paste(Image.new('RGBA',(20,20),c),(0,i*20))
        old=Image.new('RGBA',(10,20),(0,0,0,255));info={'logical':[20,40],'physical':[10,20]}
        ref,slots=q.reference_image(source,info,old)
        self.assertEqual(slots,2);self.assertEqual(ref.getpixel((5,5)),(255,0,0,255));self.assertEqual(ref.getpixel((5,15)),(0,0,255,255))

    def test_identity_mismatch_rejected(self):
        with self.assertRaises(ValueError):q.reference_image(Image.new('RGBA',(17,21)),{'logical':[20,20],'physical':[10,10]},Image.new('RGBA',(10,10)))

    def test_uneven_original_language_rows(self):
        source=Image.new('RGBA',(4,18),'red');source.paste(Image.new('RGBA',(4,4),'blue'),(0,9))
        ref,slots=q.reference_image(source,{'logical':[4,8],'physical':[4,8]},Image.new('RGBA',(4,8),'white'))
        self.assertEqual(slots,2);self.assertEqual(ref.getpixel((0,4)),(0,0,255,255));self.assertEqual(ref.getpixel((0,7)),(0,0,255,255))

    def test_unknown_raw_kept(self):
        self.assertEqual(q.process_entry((0,'marker',b'other',b'other'))[0],b'other')

    def test_palette_fallback_preserved(self):
        source=Image.new('RGBA',(64,64),(255,40,80,120));old=kimg(source.resize((32,32)),source.size,9)
        result,report=q.improve_image(old,source)
        self.assertEqual(old,result);self.assertEqual(report['skip'],'preserve-palette-eligibility')

    def test_padding_excluded_from_error(self):
        reference=np.zeros((8,8,4),np.uint8);candidate=reference.copy();candidate[4:,:,:3]=255
        weight=np.zeros((8,8),np.float32);weight[:4,:]=1
        self.assertEqual(float(q.block_errors(candidate,reference,weight).sum()),0)
        self.assertGreater(float(q.block_errors(candidate,reference).sum()),0)

    def test_invalid_bntx_rejected(self):
        with self.assertRaises(ValueError):list(q.bntx_images(b'invalid'))

if __name__=='__main__':unittest.main()
