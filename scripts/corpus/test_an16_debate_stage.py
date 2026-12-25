import io,json,unittest,xml.etree.ElementTree as ET
import an16_debate_stage as s

UID='CRSANR5L16S2024O1N109'
def fixture(paragraphs,uid=UID,date='20240130150000000',leg='16'):
    return (f'<compteRendu xmlns="{s.SCHEMA}"><uid>{uid}</uid><metadonnees><dateSeance>{date}</dateSeance><legislature>{leg}</legislature></metadonnees><contenu><point>'+''.join(f'<paragraphe><orateurs/><texte>{p}</texte></paragraphe>' for p in paragraphs)+'</point></contenu></compteRendu>').encode()

class Guard(unittest.TestCase):
    def test_strict_extract_and_contact_boundaries(self):
        a='La commission étudie les conséquences de la décision et compare les différentes observations. '*4
        b='Les résultats du débat sont consignés dans un document séparé consacré à cette question. '*4
        ledger=io.BytesIO()
        rows=list(s.records(fixture([a+'<br/>suite <italique>précise</italique>','contact test@example.invalid',b,' ', 'fin']),UID,ledger))
        self.assertEqual(len(rows),2)
        self.assertIn('suite précise',rows[0]['text'])
        self.assertNotIn('example.invalid',''.join(x['text'] for x in rows))
        events=[json.loads(l) for l in ledger.getvalue().splitlines()]
        summary=events[-1]['counts']; self.assertEqual(summary['source_paragraphs'],5)
        self.assertEqual(summary['contact_pattern'],1);self.assertEqual(summary['empty'],1);self.assertEqual(summary['short_paragraphs'],1);self.assertEqual(summary['candidate_paragraphs'],2)
        self.assertEqual([x['paragraph'] for x in events[:-1]],list(range(1,6)))
        for row in rows:
            self.assertEqual(row['metadata']['author_group'],'assemblee-nationale')
            self.assertEqual(row['metadata']['translation_group'],'an16-'+UID)
    def test_reject_dtd_uid_edition_invalid_date_unknown_markup(self):
        for raw in [b'<!DOCTYPE x>'+fixture(['x']),fixture(['x'],uid='wrong'),fixture(['x'],leg='17'),fixture(['x'],date='20241330150000000'),fixture(['<script>x</script>']),fixture(['<br>unexpected</br>'])]:
            with self.assertRaises((ValueError,ET.ParseError)):
                list(s.parse_session(raw,UID))
    def test_large_paragraph_refused_without_splitting(self):
        ledger=io.BytesIO();rows=list(s.records(fixture(['x'*(s.MAX_BODY+1)]),UID,ledger))
        self.assertEqual(rows,[])
        self.assertEqual(json.loads(ledger.getvalue().splitlines()[-1])['counts']['oversize_paragraph'],1)
if __name__=='__main__':unittest.main()
