"""Exercise the public CLI and both exporters. Set WIRING_EXE to test the native build."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET

import pymupdf as pdf


ROOT = Path(__file__).resolve().parents[1]
CLI = [os.environ["WIRING_EXE"]] if "WIRING_EXE" in os.environ else [sys.executable, ROOT / "wiring.py"]


class RenderTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / "project.json"

    def cli(self, *args, status=0, warning=None):
        result = subprocess.run([*CLI, *args], capture_output=True, encoding="utf-8")
        self.assertEqual(result.returncode, status, result.stderr)
        if warning:
            self.assertIn(warning, result.stderr)
        return json.loads(result.stdout) if not status else result.stderr

    def project(self, template, pins, **fields):
        data = {
            "version": 2, "title": "图面回归",
            "sheets": [{"id": "P01", "title": "端子和网名"}],
            "instances": [{"id": "part", "reference": "D1", "sheet": "P01",
                           "template": template, **fields}],
            "nets": [{"name": name, "members": [f"part.{pin}"], "external": True}
                     for pin, name in pins.items()],
        }
        self.path.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")

    def check_labels(self, path, labels, warning=None):
        plan = self.cli("validate", path, warning=warning)
        for suffix in (".pdf", ".svg"):
            output = self.path.with_suffix(suffix)
            rendered = self.cli("render", path, output, warning=warning)
            self.assertEqual(rendered["nets"], plan["nets"])
            with pdf.open(output) as doc:
                self.assertEqual(len(doc), 1)
                text = (doc[0].get_text() if suffix == ".pdf"
                        else ET.parse(output).findtext("{http://www.w3.org/2000/svg}desc"))
                for label in labels:
                    self.assertIn(label, text)
                self.assertLess(min(doc[0].get_pixmap().samples), 128)

    def test_component_units(self):
        self.check_labels(ROOT / "projects/模块接元件/常用元件等宽接线/project.json",
                          ["10 µH", "47 µF"])

    def test_distinct_net_names(self):
        pins = {"L": "J1 A", "N": "J1  A", "PE": "PE", "+V": "U₁", "-V": "U₂"}
        self.project("开关电源@1", pins)
        self.check_labels(self.path, pins.values(), "仅空格不同")

    def test_svg_ink_changes_with_the_net_name(self):
        # SVG descriptions preserve the input even when the path renderer loses glyphs.
        output = self.path.with_suffix(".svg")
        def pixels(name):
            self.project("开关电源@1", {"+V": name})
            self.cli("render", self.path, output)
            with pdf.open(output) as doc:
                return doc[0].get_pixmap(matrix=pdf.Matrix(2, 2)).digest
        self.assertNotEqual(pixels("U₁"), pixels("U₂"))
        self.assertNotEqual(pixels("J1 A"), pixels("J1  A"))

    def test_missing_glyph_is_reported_before_writing(self):
        self.project("开关电源@1", {"L": "TP-🚀"})
        output = self.path.with_suffix(".svg")
        for args in [("validate", self.path), ("render", self.path, output)]:
            self.assertIn("U+1F680", self.cli(*args, status=2))
        self.assertFalse(output.exists())

    def test_board_labels_are_inside_the_body(self):
        symbol = ET.parse(ROOT / "library/继电器板-1BXRR16/1/symbol.svg")
        body = symbol.find("{*}rect")
        top = float(body.get("y"))
        bottom = top + float(body.get("height"))
        for label in symbol.findall("{*}text"):
            self.assertTrue(top < float(label.get("y")) < bottom, label.text)
        pins = {pin: f"NET-{pin}" for pin in (25, 31, 44, 71, 72)}
        for rotation in (0, 90, 180, 270):
            self.project("继电器板-1BXRR16@1", pins, rotation=rotation)
            result = self.cli("render", self.path, self.path.with_suffix(".svg"))
            self.assertEqual(set(result["nets"]), set(pins.values()))

    def test_fixed_scale_and_photo_clearance(self):
        self.project("中盛继电器模块@1", {"X1": "IN"}, module_scale=0.2)
        self.cli("validate", self.path, warning="低于自动缩放下限")
        for scale, status in [(0.24, 0), (0.2, 2)]:
            self.project("串口转接器-RS485转RS232@1", {"A": "A", "B": "B", "DB9": "PORT"},
                         view="photo", module_scale=scale)
            result = self.cli("render", self.path, self.path.with_suffix(".pdf"),
                              warning="低于自动缩放下限", status=status)
            if status:
                self.assertIn("照片接点", result)

    def test_channel_end_tracks_board_size(self):
        for params, total in [({}, 16), ({"inputs": 3, "outputs": 0}, 3),
                              ({"inputs": 0, "outputs": 64}, 64)]:
            part = self.cli("part", "中盛继电器模块@1", "--parameters", json.dumps(params))
            defaults = {k: v["default"] for k, v in part["parameters"].items()}
            self.assertEqual(defaults["channel_end"], total)
            other = self.cli("part", "中盛继电器模块@1", "--parameters", json.dumps(defaults | params))
            self.assertEqual(part["ports"], other["ports"])


if __name__ == "__main__":
    unittest.main()
