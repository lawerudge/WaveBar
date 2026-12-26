"""Hermetic protocol tests for the shipped bridge. No model or HTTP calls."""
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

SRC = Path(__file__).resolve().parents[2] / "src/lyrics/translate"
class PivotTests(unittest.TestCase):
    def setUp(self):
        self.home = tempfile.TemporaryDirectory()
        self.prev = Path.cwd()
        self.addCleanup(self.home.cleanup)
        self.addCleanup(os.chdir, self.prev)
        os.chdir(self.home.name)
        Path("worker.py").write_bytes((SRC / "portable_worker.py").read_bytes())
        spec=importlib.util.spec_from_file_location("verified_bridge_test", SRC/"portable_quality.py")
        self.mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(self.mod)

    def test_only_demonstrable_echoes_and_bad_intermediates_are_quarantined(self):
        cases=[
            ("その門は閉まっている。","The gate stays shut.","THE GATE stays shut!",""),
            ("明日まで開けないで。","Don't open it.","DON’T OPEN IT!",""),
            ("地平線が光った。","地平線が光った。","Les lumières brillent.",""),
            ("列車で北へ。","The train goes north.","Le train va vers le nord.","Le train va vers le nord."),
            ("タクシー","Taxi","Taxi","Taxi"),
            ("リオ・グランデ","Rio Grande","Rio Grande","Rio Grande"),
            ("赤い灯籠","The Red Lantern","The Red Lantern","The Red Lantern"),
            ("まだ待っている。","I'm still waiting.","I’M STILL WAITING!",""),
            ("2024","2024","2024","2024"),
            ("私は待つ。","","Voyage.",""),
            ("ここに来て。","Come here.","",""),
        ]
        for a,b,c,want in cases:
            with self.subTest(middle=b,final=c): self.assertEqual(self.mod.pivot_result(a,b,c),want)

    def test_installed_modes_quarantine_only_the_failing_slots(self):
        originals=["港に行く。","冬を待つ。","港に行く。","春。"]
        middle=["We go to the port.","We wait for winter.","We go to the port.","春。"]
        final=["Nous allons au port.","WE WAIT FOR WINTER!","Nous allons au port.","Le printemps."]
        for mode in ("bb","bp","pb","pp"):
            calls=[]
            def run_leg(edge,rows):
                calls.append((edge,list(rows)))
                return list(middle if edge=="ja-en" else final)
            with self.subTest(mode=mode),patch.object(self.mod,"MODE",mode),patch.object(self.mod.legacy,"read_request",return_value=(("ja-en","en-fr"),originals)),patch.object(self.mod.legacy,"translate_direction",run_leg),patch.object(self.mod,"quality_edge",run_leg):
                result=self.mod.run()
                self.assertEqual(result["translations"],[final[0],"",final[2],""])
                self.assertEqual(calls,[("ja-en",originals),("en-fr",middle)])

    def test_verified_direct_route_never_treated_as_english_pivot(self):
        with patch.object(self.mod,"MODE","p"),patch.object(self.mod.legacy,"read_request",return_value=(("ja-en","en-ru"),["波。"])),patch.object(self.mod,"quality_edge",return_value=["Волна."]) as leg:
            self.assertEqual(self.mod.run()["translations"],["Волна."])
            leg.assert_called_once_with("ja-ru",["波。"])

    def test_misaligned_model_reply_is_not_zipped_or_shown(self):
        with patch.object(self.mod,"MODE","bb"),patch.object(self.mod.legacy,"read_request",return_value=(("ja-en","en-fr"),["冬","夏"])),patch.object(self.mod.legacy,"translate_direction",return_value=["Winter."]):
            with self.assertRaises(self.mod.legacy.Refusal): self.mod.run()

if __name__=="__main__": unittest.main()
