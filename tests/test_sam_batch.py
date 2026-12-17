"""Batch registration is lazy; two separate runs get one predictor but separate QA evidence."""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import json
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
from bootstrap import activate_paths
activate_paths()
import numpy as np
from PIL import Image
import layers
import sam_batch as batch
import workspace


class BatchPredictorTest(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root=Path(self.tmp.name)
        self.jobs=[]
        for i in range(2):
            rgb=np.zeros((32,32,3),np.uint8)
            rgb[4+i:21+i,6:21]=155+i
            source=self.root/f'image-{i}.png'
            Image.fromarray(rgb).save(source)
            run=Path(workspace.prepare(source)['run'])
            plan={'schema_version':1,'oriented_size':[32,32],'source_sha256':workspace.digest(source),
                  'vl_review':{'branch':'B','inspected':True,'reason':'solid square','background_kind':'solid'},
                  'background':{'rgb':[0,0,0],'known_points':[[0,0]]},
                  'regions':[{'id':'square','kind':'opaque_subject','selector':{'backend':'mobilesam',
                      'targets':[{'box':[3,3,24,24],'positive':[[10,10]],'negative':[]}]}}]}
            self.jobs.append((rgb,plan,run))
        self.runs=[j[2] for j in self.jobs]

    def test_register_stop_and_reject_duplicate_without_starting_torch(self):
        with patch('sam_batch.subprocess.Popen',side_effect=AssertionError('eager launch')):
            with self.assertRaises(ValueError):batch.start([self.runs[0]]*2)
            batch.start(self.runs)
            batch.start(self.runs)
            batch.stop(self.runs)
            self.assertIsNone(batch.submit(self.runs[1],{},[]))

    def test_missing_anchor_and_bad_membership(self):
        batch.start(self.runs)
        path=self.runs[1]/batch.TICKET
        original=batch.read(path)
        batch.atomic(path,{**original,'token':'0'*32})
        self.assertIsNone(batch.submit(self.runs[1],{},[]))
        batch.atomic(path,original)
        workspace.cleanup(self.root/'image-0.png',self.runs[0])
        self.assertIsNone(batch.submit(self.runs[1],{},[]))

    def test_batch_loads_once_and_unchanged_result_gets_same_per_target_qa(self):
        class Predictor:
            def reset_image(self): pass
        def predict(model,rgb,plan,run,manifest,pending):
            for region,i,target,ctx,path in pending:
                actual=rgb[:,:,0]>0
                masks=np.stack([actual,actual,np.ones_like(actual)])
                layers.save_sam_prediction(path,ctx,masks,np.array([.95,.7,.1],np.float32))
        manifest={'checkpoint_sha256':'c'*64}
        with (patch.object(layers,'skill_root',return_value=self.root),
              patch.object(layers,'bundle_check',return_value=manifest),
              patch.object(layers,'load_mobile_predictor',return_value=Predictor()) as load,
              patch.object(layers,'predict_mobile_targets',side_effect=predict),
              patch.object(batch,'launch')):
            batch.start(self.runs)
            thread=threading.Thread(target=batch.serve,args=(self.runs[0],))
            thread.start()
            try:
                with ThreadPoolExecutor(2) as pool:
                    results=list(pool.map(lambda j:layers.mobile_regions(*j),self.jobs))
                self.assertEqual(load.call_count,1)
                for (rgb,plan,run),(selected,report) in zip(self.jobs,results):
                    np.testing.assert_array_equal(selected['square'],rgb[:,:,0]>0)
                    self.assertEqual(batch.read(run/'sam-last-timing.json')['execution'],'batch')
                    _,report_again=layers.mobile_regions(rgb,plan,run)
                    self.assertEqual(report,report_again)
            finally:
                batch.stop(self.runs)
                thread.join(5)
                self.assertFalse(thread.is_alive())
            # A stopped service falls back to the same one-shot path for a changed prompt.
            rgb,plan,run=self.jobs[-1]
            plan['regions'][0]['selector']['targets'][0]['positive']=[[11,11]]
            layers.mobile_regions(rgb,plan,run)
            self.assertEqual(load.call_count,2)
            self.assertEqual(batch.read(run/'sam-last-timing.json')['execution'],'one_shot')


if __name__=='__main__':
    unittest.main()