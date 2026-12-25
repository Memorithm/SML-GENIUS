import unittest,json
import an_written_qa_stage as s
UID='QANR5L15QE1'
Q='La demande porte sur les procédures et les conditions de mise en œuvre du dispositif. '*3
A='Le gouvernement indique les modalités d’application, sous réserve des conditions prévues. '*3
def fixture(q=Q,a=A,qd='12/09/2017',ad='01/10/2017',uid=UID):
    def item(t,d):return {'infoJO':{'typeJO':'JO_QUESTION','dateJO':d},'texte':t}
    return {'question':{'uid':uid,'identifiant':{'legislature':'15'},'type':'QE','auteur':{'private':'not copied'},'textesQuestion':{'texteQuestion':item(q,qd)},'textesReponse':None if a is None else {'texteReponse':item(a,ad)}}}
class QA(unittest.TestCase):
    def test_pair_preserves_publication_order_and_not_truth(self):
        r,pin,size=s.record(s.enc(fixture(Q+'<br/>suite <em>utile</em>',A)),UID,15)
        self.assertIn('2017-09-12',r['text']);self.assertIn('2017-10-01',r['text']);self.assertIn('suite utile',r['text'])
        self.assertNotIn('private',json.dumps(r));self.assertTrue(r['metadata']['historical_reply_not_truth_verified'])
        self.assertEqual(len(pin),64);self.assertGreater(size,256)
    def test_absence_versions_contact_markup_dates_refused(self):
        variants=[(fixture(a=None),'no_answer'),(fixture(a=A+'<table><tr><td>unsafe flatten</td></tr></table>'),'markup_or_table'),(fixture(a=A+' test@example.invalid'),'contact_pattern'),(fixture(ad='01/08/2017'),'answer_before_question'),(fixture(qd='31/02/2017'),'date_shape'),(fixture(a=A+'<script>unsafe</script>'),'markup_or_table')]
        x=fixture();x['question']['textesReponse']['texteReponse']=[x['question']['textesReponse']['texteReponse']]*2;variants.append((x,'multiple_versions'))
        for data,reason in variants:
            with self.assertRaisesRegex(s.Withhold,reason):s.record(s.enc(data),UID,15)
    def test_duplicate_pair_content_is_date_invariant_but_identity_is_not(self):
        r,p,_=s.record(s.enc(fixture()),UID,15)
        uid='QANR5L15QE2';x,h,_=s.record(s.enc(fixture(ad='02/10/2017',uid=uid)),uid,15)
        self.assertEqual(p,h);self.assertNotEqual(r['id'],x['id']);self.assertNotEqual(s.H(r['text'].encode()),s.H(x['text'].encode()))
        with self.assertRaises(ValueError):s.record(s.enc(fixture()),uid,15)
if __name__=='__main__':unittest.main()
