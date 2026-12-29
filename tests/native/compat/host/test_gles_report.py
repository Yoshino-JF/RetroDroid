from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[4] / 'native/compat/host'))
from gles_report import summarize


class ReportTest(unittest.TestCase):
    def test_separate_units_and_threads(self):
        prefix = '12-29 10:00:00.001  1000  1001 I RDGLES  : '
        a = prefix + 'guestFrame=120 calls=600 draws=360 uploads=12 submitMs=240.000'
        b = prefix + 'present=120 swapMs=120.000 maxSwapMs=10.000 failed=1'
        rows = list(summarize([a, a.replace('guestFrame', 'batch'), a.replace('1000 ', '2000 '),
                               b, b.replace('10.000', '9.000'), b.replace('1001', '1002')]))
        self.assertEqual(len(rows), 5)
        self.assertIn('pid=1000 tid=1001 present=240 meanMs=1.000 maxSwapMs=10.000 failed=2', rows)
        self.assertIn('pid=1000 tid=1001 batch=120 meanMs=2.000 calls/unit=5.00 draws/unit=3.00 uploads/unit=0.10', rows)

    def test_incomplete(self):
        self.assertEqual(list(summarize(['1 2 I RDGLES: guestFrame=120 calls=200', 'garbage'])), [])


if __name__ == '__main__':
    unittest.main()
