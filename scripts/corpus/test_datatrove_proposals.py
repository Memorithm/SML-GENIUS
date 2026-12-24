#!/usr/bin/env python3
"""Synthetic signature format counter-controls; no DataTrove execution here."""
import struct, unittest
from datatrove_proposals import canonical,sha,freeze,signature_receipt,bucket_receipt,signature_root,expand,native_id,REV

def fixture(n=3):
    cfg={'datatrove_revision':REV,'config_sha256':'a'*64,'reader_sha256':'b'*64,'bands':1,'hashes_per_band':1}
    ranks=[{'rank':0,'shards':['c'*64],'documents':[{'id':f'doc{i}','record_sha256':sha(str(i).encode()),'shard':0} for i in range(n)]}]
    roster=freeze(cfg,ranks);pin=sha(canonical(roster));sig={(0,0):b''.join(struct.pack('<QI',3,i) for i in range(n))};sr={(0,0):signature_receipt(pin,0,0,sig[(0,0)],completed=True)};root,_=signature_root(roster,pin,roster,sig,sr)
    raw=b''.join(struct.pack('<4I',0,i,0,i+1) for i in range(n-1));return roster,pin,sig,sr,root,raw

class Proposals(unittest.TestCase):
    def apply(self,n=3,raw=None):
        roster,pin,sig,sr,root,normal=fixture(n);raw=normal if raw is None else raw
        rec={0:bucket_receipt(pin,root,0,raw,completed=True)}
        return expand(roster,pin,roster,sig,sr,{0:raw},rec)
    def test_chain_expands_nonadjacent(self):
        t,r=self.apply();pairs={tuple(l.split('\t')) for l in t.decode().splitlines()[1:]};self.assertEqual(len(pairs),3);self.assertIn(tuple(sorted((native_id('doc0'),native_id('doc2')))),pairs);self.assertEqual(r['observed_bucket_edges'],2);self.assertEqual(r['additional_pair_occurrences'],1);self.assertFalse(r['near_search_complete']);self.assertFalse(r['admitted'])
    def test_self_consistent_omission(self):
        with self.assertRaisesRegex(ValueError,'incomplete'):self.apply(raw=struct.pack('<4I',0,0,0,1))
    def test_disconnected_cycle(self):
        raw=b''.join(struct.pack('<4I',0,a,0,b) for a,b in [(0,1),(1,2),(0,2)])
        with self.assertRaisesRegex(ValueError,'disconnected'):self.apply(4,raw)
    def test_invalid_endpoint(self):
        with self.assertRaisesRegex(ValueError,'endpoint'):self.apply(raw=struct.pack('<4I',0,0,0,4294967295)+struct.pack('<4I',0,1,0,2))
    def test_same_size_tamper_and_missing_bucket(self):
        roster,pin,sig,sr,root,raw=fixture();receipt={0:bucket_receipt(pin,root,0,raw,completed=True)}
        with self.assertRaisesRegex(ValueError,'receipt mismatch'):expand(roster,pin,roster,sig,sr,{0:bytes([1])+raw[1:]},receipt)
        with self.assertRaisesRegex(ValueError,'missing/extra bucket'):expand(roster,pin,roster,sig,sr,{},receipt)
    def test_signature_roster_drift(self):
        roster,pin,sig,sr,root,raw=fixture();receipt={0:bucket_receipt(pin,root,0,raw,completed=True)}
        altered=dict(roster);altered['ranks']=[dict(roster['ranks'][0],documents=list(reversed(roster['ranks'][0]['documents'])))];
        with self.assertRaisesRegex(ValueError,'changed roster'):expand(roster,pin,altered,sig,sr,{0:raw},receipt)
        with self.assertRaisesRegex(ValueError,'signature receipt mismatch'):expand(roster,pin,roster,{(0,0):sig[(0,0)][:-1]+b'\xff'},sr,{0:raw},receipt)
    def test_cap_refuses_collision_flood(self):
        with self.assertRaisesRegex(ValueError,'unique cap'):self.apply(92)

if __name__=='__main__':unittest.main(verbosity=2)
