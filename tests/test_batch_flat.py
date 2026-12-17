"""Batch decisions must distinguish individual sources, candidates and actual visual review."""
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
import workflow as flow
import batch_flat as batch
from PIL import Image, ImageDraw


class BatchFlatTest(unittest.TestCase):
    def test_grouped_selection_and_hash_bound_mixed_decisions(self):
        with tempfile.TemporaryDirectory() as td:
            sources = []
            for number in range(3):
                source = Path(td)/f'样品 {number}.png'
                im = Image.new('RGB',(160,128))
                ImageDraw.Draw(im).ellipse((20+number,33,120,103), fill='#ddddee')
                im.save(source)
                sources.append(source)
            sheet = batch.source_sheets(sources)
            run = Path(sheet['run'])
            self.assertTrue(Path(sheet['source_pages'][0]).is_file())
            picks = [('1','Visible pale ring'),('3','Third shape is flat')]
            with self.assertRaises(ValueError):
                batch.render_selection(run,picks,False,1)
            result = batch.render_selection(run,picks,True,1)
            self.assertEqual([j['id'] for j in result['deferred']],[2])
            self.assertFalse(any(Path(j['final']).exists() for j in sheet['jobs']))
            review_run = Path(result['review_run'])
            decisions = [('1','pass','Clean bright outline across backgrounds'),('3','defer','Need a closer local edge')]
            with self.assertRaises(ValueError):
                batch.decide_group(review_run,decisions,['light'])
            with self.assertRaises(ValueError):
                batch.decide_group(review_run,decisions[:1],flow.REVIEW_VIEWS)
            candidate = Path(result['candidates'][1]['run'])/'v1'/'subject.png'
            before = candidate.read_bytes()
            candidate.write_bytes(before+b'x')
            with self.assertRaisesRegex(ValueError,'Stale'):
                batch.decide_group(review_run,decisions,flow.REVIEW_VIEWS)
            candidate.write_bytes(before)
            self.assertFalse((review_run/'v1'/'vl_review.json').exists())
            output = batch.decide_group(review_run,decisions,flow.REVIEW_VIEWS)
            self.assertTrue(Path(output['results'][0]['output']).exists())
            self.assertFalse(Path(sheet['jobs'][2]['final']).exists())
            self.assertTrue(Path(sheet['jobs'][1]['run']).exists())
            for job in sheet['jobs'][1:]:
                flow.cleanup(Path(job['source']),Path(job['run']))
            self.assertFalse((Path(td)/'.tmp').exists())
