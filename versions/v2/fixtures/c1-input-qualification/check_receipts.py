"""Synthetic receipt-boundary tests only; never real C1 evidence."""
import importlib.util,json,pathlib,tempfile,unittest
p=pathlib.Path(__file__).with_name('control.py');spec=importlib.util.spec_from_file_location('qualify',p);q=importlib.util.module_from_spec(spec);spec.loader.exec_module(q)
class Proof(unittest.TestCase):
    def fixture(self,root,endpoint_time=600_999_999,mid=99.,settings=7):
        (root/'study').mkdir()
        def point(observed,received,price,seq):return dict(observed_at_us=observed,received_at_us=received,event_at_us=received-1,
            calculated_at_us=received+1,published_at_us=received+2,midpoint=price,generation=1,sequence=seq,publication_revision=seq)
        header=dict(schema='c1-native-qualification-v2',settings_fingerprint=settings,horizon_us=600_000_000,raw_archive=False,predictive_admission=False)
        origin=dict(type='native_origin',index=0,origin_us=1_000_000,deadline_us=601_000_000,
            reference=point(1_000_000,900_000,100.,1),features=[2.,.2,3.,4.,.1,5.],same_settings_arc=True,
            sources=[dict(owner='Context',route='canonical-context-sampled-v2',instrument='BTCUSDT',generation=1,sequence=1),
            dict(owner='ExecutedFlow',route='flow',instrument='BTCUSDT',generation=1,sequence=1),
            dict(owner='Liquidity',route='book',instrument='BTCUSDT',generation=1,sequence=1)])
        def stamp(owner,seq):return dict(owner=owner,instrument='BTCUSDT',route='book',generation=1,sequence=seq,valid=True,
            event_at_us=899_900,received_at_us=899_900,calculated_at_us=899_901,published_at_us=899_902,window_generation=1)
        origin['sampled_proof']=dict(series_epoch=1,cadence_us=5_000_000,fast=dict(window_us=120_000_000,first_index=626,last_index=649,observations=24,
            predecessor_index=625,predecessor_known=True,contributions_observed=True),slow=dict(window_us=3_600_000_000,first_index=1,last_index=649,
            observations=649,predecessor_index=0,predecessor_known=True,contributions_observed=True))
        origin['selection']=dict(pair=dict(window_us=0,current=stamp('Liquidity',2),previous=stamp('Liquidity',1)),
            metrics=[dict(reason='None',source=stamp('Context',1),scope=dict(previous_sequence=1)) for _ in range(6)])
        label=dict(type='terminal_label',index=0,state='Matured(EvaluationOutcome)',deadline_us=601_000_000,
            endpoint=point(endpoint_time,600_900_000,mid,2),return_bps=10000*(mid/100.-1))
        for name,obj in [('header.json',header),('origins.jsonl',origin),('labels.jsonl',label)]:
            (root/'study'/name).write_text(json.dumps(obj)+'\n')
    def test_real_receipt_rule_accepts_negative_returns_without_selecting_profit(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-c1-receipt-') as t:
            root=pathlib.Path(t);self.fixture(root);r=q.verify_proof(root,'7');self.assertLess(r['return_bps'],0)
    def test_after_deadline_endpoint_is_never_a_proof(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-c1-receipt-') as t:
            root=pathlib.Path(t);self.fixture(root,endpoint_time=601_000_001)
            with self.assertRaises(RuntimeError):q.verify_proof(root,'7')
    def test_different_settings_is_never_a_proof(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-c1-receipt-') as t:
            root=pathlib.Path(t);self.fixture(root,settings=8)
            with self.assertRaises(RuntimeError):q.verify_proof(root,'7')
    def test_a_label_without_its_six_input_origin_is_never_a_proof(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-c1-receipt-') as t:
            root=pathlib.Path(t);self.fixture(root);(root/'study/origins.jsonl').write_text('')
            with self.assertRaises(RuntimeError):q.verify_proof(root,'7')
    def test_uncertified_oldest_return_is_never_a_proof(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-c1-receipt-') as t:
            root=pathlib.Path(t);self.fixture(root);p=root/'study/origins.jsonl';r=json.loads(p.read_text());r['sampled_proof']['slow']['predecessor_known']=False;p.write_text(json.dumps(r)+'\n')
            with self.assertRaises(RuntimeError):q.verify_proof(root,'7')
    def test_pair_predecessor_from_another_generation_is_never_a_proof(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-c1-receipt-') as t:
            root=pathlib.Path(t);self.fixture(root);p=root/'study/origins.jsonl';r=json.loads(p.read_text());r['selection']['pair']['previous']['generation']=2;p.write_text(json.dumps(r)+'\n')
            with self.assertRaises(RuntimeError):q.verify_proof(root,'7')
    def test_applied_ten_minute_profile_uses_two_minute_fast_window(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-c1-receipt-') as t:
            root=pathlib.Path(t);self.fixture(root);self.assertEqual(q.verify_proof(root,'7')['index'],0)
if __name__=='__main__':unittest.main()
