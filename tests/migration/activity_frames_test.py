"""Self-check the visual verifier. These hand-authored 3x3 images are NOT app evidence."""
import tempfile
import unittest
from pathlib import Path
from activity_frames import validate

B,O,Y,P=[bytes(c) for c in [(22,84,151),(201,85,38),(245,226,74),(199,52,160)]]
H=b"P6\n3 3\n255\n"


class Tester(unittest.TestCase):
    def test_cases(self):
        with tempfile.TemporaryDirectory() as t:
            p=Path(t)/"owned.ppm"
            def outcome(image,field):
                p.write_bytes(image)
                return validate(p, field)[:2]
            tile=b"".join([Y,B,B,B,B,B,B,B,P])
            orange=b"".join([Y,O,O,O,O,O,O,O,P])
            self.assertEqual(outcome(H+tile,B),(3,3))
            self.assertEqual(outcome(H+orange,O),(3,3))
            for label,image,field in [
                ("missing-event",H+tile,O),("vertical-flip",H+tile[18:]+tile[9:18]+tile[:9],B),
                ("blank",H+B*9,B),("bad-width",b"P6 0 3 255\n",B),("truncated",H+tile[:-1],B),
                ("trailing",H+tile+b"\x00",B),("short-header",b"P6\n",B),
                ("oversize",b"P6 4100 3 255\n",B)
            ]:
                with self.subTest(label=label),self.assertRaises(ValueError):
                    outcome(image,field)


if __name__ == "__main__":
    unittest.main()
