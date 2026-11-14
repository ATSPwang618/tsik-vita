import importlib.util,unittest
from pathlib import Path
import numpy as np
from PIL import Image
from restore_tsukihime_quality import kimg
from vita_image_metadata import image_info,native_display
spec=importlib.util.spec_from_file_location('tier',Path(__file__).with_name('build-tsukihime-display-tier.py'))
t=importlib.util.module_from_spec(spec);spec.loader.exec_module(t)

class DisplayTier(unittest.TestCase):
    def source(self):
        y,x=np.indices((144,256));a=np.stack((x%256,(y*2)%256,(x*3+y)%256,np.full_like(x,255)),axis=-1).astype('uint8')
        return Image.fromarray(a)

    def test_original_detail_with_identical_storage_and_exact_fallback(self):
        source=self.source();old=kimg(source.resize((80,46)),source.size,9)
        dual,report=t.improve(old,source)
        self.assertNotIn('skip',report)
        high,end=native_display(dual)
        self.assertEqual(dual[:len(old)],old)
        self.assertEqual(image_info(dual)['physical'],[80,46])
        self.assertGreater(image_info(high)['physical'][0],80)
        self.assertEqual(image_info(high)['gpu_payload_bytes'],image_info(old)['gpu_payload_bytes'])
        self.assertEqual(end,len(dual))
        self.assertLess(report['rgb_sse_after'],report['rgb_sse_before'])

    def test_target_never_crosses_backing_or_axis_budget(self):
        for w,h in [(480,270),(192,669),(360,359),(512,256),(255,510)]:
            info=dict(physical=[w,h],backing=[1<<(w-1).bit_length(),1<<(h-1).bit_length()],logical=[w*4,h*4])
            nw,nh=t.target_size(info)
            self.assertLessEqual(nw,info['backing'][0]);self.assertLessEqual(nh,info['backing'][1])
            self.assertLessEqual(max(nw,nh),960)
        self.assertEqual(t.target_size(dict(physical=[480,270],backing=[512,512],logical=[1920,1080])),(512,288))

    def test_language_and_palette_are_untouched(self):
        old=kimg(Image.new('RGBA',(80,46),'red'),(256,144),9)
        self.assertEqual(t.improve(old,self.source())[0],old)
        source=self.source();old=kimg(source.resize((80,46)),(256,72),9)
        self.assertEqual(t.improve(old,source)[0],old)

    def test_transparent_fine_edges_have_bounded_alpha_error(self):
        source=self.source();y,x=np.indices((144,256))
        source.putalpha(Image.fromarray(np.uint8(np.clip((x-50)*8,0,255))))
        old=kimg(source.resize((80,46)),source.size,9)
        dual,report=t.improve(old,source)
        self.assertNotIn('skip',report)
        self.assertLessEqual(report['alpha_resample_max'],36)
        self.assertLessEqual(report['alpha_resample_mae'],2)
        self.assertEqual(dual[:len(old)],old)

    def test_malformed_tier_rejected_not_silently_loaded(self):
        source=self.source();old=kimg(source.resize((80,46)),source.size,9)
        dual,_=t.improve(old,source)
        for off in [len(old),len(old)+4,len(old)+12,len(old)+16+8]:
            bad=bytearray(dual);bad[off]^=1
            with self.assertRaises(ValueError):native_display(bad)
        with self.assertRaises(ValueError):native_display(dual[:-1])
        with self.assertRaises(ValueError):native_display(dual+b'bad')

    def test_legacy_zero_sector_padding(self):
        old=kimg(self.source().resize((80,46)),(256,144),9)
        selected,end=native_display(old+b'\0'*((-len(old))%2048))
        self.assertEqual(selected,old);self.assertEqual(end,len(old))

    def test_export_selects_display_but_legacy_rewriter_cannot_discard_it(self):
        source=self.source();old=kimg(source.resize((80,46)),source.size,9);dual,_=t.improve(old,source)
        spec=importlib.util.spec_from_file_location('export',Path(__file__).with_name('export-tsukihime-images.py'))
        export=importlib.util.module_from_spec(spec);spec.loader.exec_module(export)
        _,selected,info=next(export.members(dual))
        self.assertEqual(selected,native_display(dual)[0]);self.assertNotEqual(info['physical'],[80,46])
        with self.assertRaises(ValueError):t.q.members(dual)

if __name__=='__main__':unittest.main()
