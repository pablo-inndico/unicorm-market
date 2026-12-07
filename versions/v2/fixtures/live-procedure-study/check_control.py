"""Finite control-boundary proofs. No real socket, exchange or empirical labels."""
import importlib.util,pathlib,tempfile,unittest
from unittest.mock import patch
path=pathlib.Path(__file__).with_name('control.py')
spec=importlib.util.spec_from_file_location('control',path);control=importlib.util.module_from_spec(spec);spec.loader.exec_module(control)
class Socket:
    def __init__(self,parts):self.parts=iter(parts);self.sent=None
    def __enter__(self):return self
    def __exit__(self,*args):pass
    def settimeout(self,value):assert value==.5
    def connect(self,path):self.path=path
    def sendall(self,data):self.sent=data
    def recv(self,n):return next(self.parts,b'')
class Proof(unittest.TestCase):
    def test_partial_control_frame_keeps_typed_closed_only_command(self):
        s=Socket([b'OK',b'|ready\n'])
        with patch.object(control.socket,'socket',return_value=s):
            self.assertEqual(control.request('/tmp/owned.sock','MARKET_TOGGLE'),b'OK|ready\n')
        self.assertEqual(s.sent,b'MARKET_TOGGLE\n')
    def test_refusal_and_incomplete_frame_are_terminal(self):
        for parts in [[b'ERROR|session open\n'],[b'OK']]:
            with patch.object(control.socket,'socket',return_value=Socket(parts)):
                with self.assertRaises(RuntimeError):control.request('/tmp/owned.sock','OPEN')
    def test_frame_limit_is_finite(self):
        with patch.object(control.socket,'socket',return_value=Socket([b'x'*4096]*65)):
            with self.assertRaisesRegex(RuntimeError,'FRAME_BUDGET'):control.request('/tmp/owned.sock','OPEN')
    def test_disk_accounting_includes_nested_metadata_but_exempts_owned_executable(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-622-control-') as p:
            root=pathlib.Path(p);(root/'study').mkdir();(root/'study/rows').write_bytes(b'123')
            (root/'v2-runtime-service').write_bytes(b'0'*10);(root/'meta').write_bytes(b'12')
            self.assertEqual(control.payload_size(root),5)
    def test_interruption_receipt_censors_only_unresolved_owned_native_origins(self):
        with tempfile.TemporaryDirectory(prefix='unicorm-622-receipt-') as p:
            root=pathlib.Path(p);(root/'study').mkdir()
            (root/'study/origins.jsonl').write_text('{"type":"native_origin","index":0}\n{"type":"native_origin","index":1}\n{"type":"slot_audit","number":2}\n')
            (root/'study/labels.jsonl').write_text('{"type":"terminal_label","index":1,"return_bps":2.0}\n')
            result=control.interruption_receipt(root,'OPERATOR_INTERRUPTION')
            self.assertEqual(result['censored_native_indices'],[0])
            self.assertFalse(result['predictive_admission'])
            self.assertEqual(result['result_policy'],'no endpoint invented; no restoration')
if __name__=='__main__':unittest.main()
