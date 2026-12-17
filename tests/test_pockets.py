"""Two indistinguishable source colors with different intended outcomes."""
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch as mock_patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from bootstrap import activate_paths
activate_paths()
import numpy as np
from PIL import Image
import pockets
import workflow as flow
from workspace import prepare,digest


class PocketTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.source = Path(self.tmp.name)/'shapes.png'
        rgb = np.zeros((120,160,3),np.uint8)
        rgb[10:110,10:150] = (235,235,235)
        for x in (45,105):
            rgb[40:74,x:x+23] = 112
            rgb[41:73,x+1:x+22] = 0
        Image.fromarray(rgb).save(self.source)
        self.run = Path(prepare(self.source)['run'])
        self.recipe = {'profile':'flat','base':{'method':'connected'},'background':{'rgb':[0]*3},
                       'reason':'Synthetic opaque plate contains one cut-through opening and one intentional dark mark.'}
        flow.process(self.run,self.recipe,True)

    def ids(self,revision='v1'):
        return pockets.list_pockets(self.run,revision)['pockets']

    def select(self,revision,ids,views=None):
        return pockets.patch(self.run,revision,ids,'Selected opening only; adjacent dark pigment stays.',True,
                             views or flow.REVIEW_VIEWS)

    def test_selected_only_local_edges_and_exact_review(self):
        entries=self.ids()
        self.assertEqual(len(entries),2)
        selected=next(e['id'] for e in entries if e['box'][0]<80)
        original_hash=digest(self.run/'v1'/'subject.png')
        with mock_patch.object(flow,'render_basic',side_effect=AssertionError('Patch rerendered unchanged layers')):
            result=self.select('v1',[selected])
        self.assertEqual(result['status'],'needs_visual_review')
        self.assertTrue((self.run/'v2'/'pocket_edges.png').is_file())
        self.assertEqual(digest(self.run/'v1'/'subject.png'),original_hash)
        with Image.open(self.run/'v1'/'subject.png') as old,Image.open(self.run/'v2'/'subject.png') as new:
            a,b=np.array(old),np.array(new)
            self.assertTrue(np.array_equal(a[:,75:],b[:,75:]))
            self.assertEqual(b[49,50,3],0)
            self.assertTrue(110<b[40,50,3]<145)
            self.assertGreaterEqual(b[40,50,0],230)
            self.assertEqual(b[49,110,3],255)
        with self.assertRaises(ValueError):
            flow.review(self.run,'pass','Inspected regular board only',flow.REVIEW_VIEWS,[])
        with self.assertRaises(FileNotFoundError): flow.finish(self.run)
        flow.review(self.run,'pass','Actual site and full check exercised by test.',flow.REVIEW_VIEWS+['pocket_edges'],[])
        self.assertTrue(flow.finish(self.run)['cleanup']['tmp_removed'])

    def test_reject_changed_evidence_invalid_ids_and_stale_revisions(self):
        entries=self.ids()
        with self.assertRaises(ValueError): self.select('v1',[87])
        with self.assertRaises(ValueError): self.select('not-v1',[1])
        with self.assertRaises(ValueError): pockets.patch(self.run,'v1',[1],'unviewed',False,flow.REVIEW_VIEWS)
        with (self.run/'v1'/'pocket_board.png').open('ab') as f: f.write(b'stale')
        with self.assertRaises(ValueError): self.select('v1',[entries[0]['id']])

    def test_normal_revision_replays_previous_visual_selection(self):
        selected=self.ids()[0]['id']
        self.select('v1',[selected])
        flow.review(self.run,'revise','Correct exterior base edge only',flow.REVIEW_VIEWS+['pocket_edges'],['base'])
        result=flow.revise(self.run,{'base':{'edge_radius':1}})
        self.assertEqual(result['revision'],'v3')
        self.assertIn('pocket_edges',result['evidence'])
        self.assertEqual(self.ids('v3')[0]['box'][0],106)
        with self.assertRaises(ValueError): self.select('v3',[1])

    def test_protected_core_blocks_change_and_preserves_parent_candidate(self):
        from copy import deepcopy
        real=pockets.replay
        def with_core(source,run,revision,plan,**kwargs):
            plan=deepcopy(plan);plan['regions']=[{'id':'plate'}]
            mask=np.zeros((120,160),np.uint8);mask[41:73,46:67]=255
            Image.fromarray(mask).save(run/revision/'plate_core.png')
            return real(source,run,revision,plan,**kwargs)
        first=self.ids()[0]['id']
        with mock_patch.object(pockets,'replay',side_effect=with_core):
            with self.assertRaisesRegex(ValueError,'protected core'): self.select('v1',[first])
        self.assertEqual(flow.read(self.run/flow.STATE)['revision'],'v1')


if __name__=='__main__':
    unittest.main()
