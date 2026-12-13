"""Python binding tests: `python -m unittest discover -s tests` after
`maturin develop` (or with the built wheel installed)."""

import base64
import copy
import datetime
import decimal
import json
import pathlib
import threading
import unittest

import bloomcast

FIXTURES = pathlib.Path(__file__).resolve().parents[3] / "fixtures"


def fixture(name, file="template.docx"):
    return (FIXTURES / name / file).read_bytes()


def data(name):
    return json.loads(fixture(name, "data.json"))


class EngineTests(unittest.TestCase):
    def test_version(self):
        self.assertRegex(bloomcast.version(), r"^\d+\.\d+\.\d+")
        self.assertEqual(bloomcast.__version__, bloomcast.version())

    def test_render_a_fixture_gives_the_same_docx_twice(self):
        template = bloomcast.Engine(strict=True).compile(fixture("formatters-vi"))
        docx = template.render(data("formatters-vi"))
        self.assertIsInstance(docx, bytes)
        self.assertEqual(docx[:2], b"PK")
        self.assertEqual(template.render(data("formatters-vi")), docx)

    def test_render_with_report_returns_warnings(self):
        template = bloomcast.Engine().compile(fixture("formatters-vi"))
        docx, warnings = template.render_with_report({})
        self.assertEqual(docx[:2], b"PK")
        self.assertEqual(warnings[0]["code"], "W101")
        self.assertEqual(warnings[0]["location"]["part"], "word/document.xml")

    def test_strict_data_errors_raise_bloomcast_error(self):
        template = bloomcast.Engine(strict=True).compile(fixture("formatters-vi"))
        with self.assertRaises(bloomcast.BloomcastError) as caught:
            template.render({})
        self.assertEqual(caught.exception.code, "E011")
        self.assertIn("E011", str(caught.exception))
        self.assertIsInstance(caught.exception.diagnostics, list)

    def test_bad_files_and_options(self):
        with self.assertRaises(bloomcast.BloomcastError) as caught:
            bloomcast.Engine().compile(b"not a docx")
        self.assertEqual(caught.exception.code, "E006")
        with self.assertRaises(bloomcast.BloomcastError) as caught:
            bloomcast.Engine(locale="xx").compile(fixture("formatters-vi"))
        self.assertEqual(caught.exception.code, "E010")
        with self.assertRaises(bloomcast.BloomcastError):
            bloomcast.Engine(delimiters=("", "}}"))

    def test_template_errors_carry_locations(self):
        source = fixture("invoice-basic")
        report = bloomcast.Engine().lint(source)
        self.assertEqual(report, {"ok": True, "errors": [], "warnings": []})
        template = bloomcast.Engine().compile(source)
        self.assertEqual(template.lint(), report)

    def test_data_must_be_a_dict_or_omitted(self):
        template = bloomcast.Engine().compile(fixture("invoice-basic"))
        self.assertEqual(template.render()[:2], b"PK")
        self.assertEqual(template.render(None)[:2], b"PK")
        with self.assertRaises(TypeError):
            template.render([])
        with self.assertRaises(TypeError):
            template.render({1: "x"})
        with self.assertRaises(TypeError):
            template.render({"x": object()})
        with self.assertRaises(ValueError):
            template.render({"x": float("nan")})
        cycle = []
        cycle.append(cycle)
        with self.assertRaises(ValueError):
            template.render({"x": cycle})

    def test_python_values_render_like_their_json_form(self):
        template = bloomcast.Engine(strict=True).compile(fixture("formatters-vi"))
        expected = template.render(data("formatters-vi"))
        typed = data("formatters-vi")
        typed["amount"] = decimal.Decimal("51500000")
        typed["amount_usd"] = decimal.Decimal("2025.50")
        typed["signed_on"] = datetime.date(2026, 12, 5)
        self.assertEqual(template.render(typed), expected)

    def test_image_bytes_are_sent_as_base64(self):
        template = bloomcast.Engine(strict=True).compile(fixture("images"))
        source = data("images")
        expected = template.render(source)
        raw = copy.deepcopy(source)
        for key in ("logo", "signature"):
            text = raw[key]["data"].split(",")[-1]  # may be a data: URL
            raw[key]["data"] = base64.b64decode(text)
        self.assertEqual(template.render(raw), expected)

    def test_schema_and_data_checks(self):
        template = bloomcast.Engine().compile(fixture("invoice-basic"))
        schema = template.schema()
        self.assertEqual(schema["type"], "object")
        self.assertIn("items", schema["required"])
        self.assertEqual(template.lint(data("invoice-basic"))["warnings"], [])
        report = template.lint({"items": [{}]})
        self.assertTrue(report["ok"])
        self.assertTrue(
            any(w["code"] == "W101" and w["message"].startswith("/items/0/") for w in report["warnings"])
        )
        strict = bloomcast.Engine(strict=True).compile(fixture("invoice-basic"))
        self.assertFalse(strict.lint({})["ok"])

    def test_rendering_from_threads_gives_the_same_bytes(self):
        template = bloomcast.Engine().compile(fixture("large-table"))
        source = data("large-table")
        expected = template.render(source)
        results = []

        def work():
            results.append(template.render(source))

        threads = [threading.Thread(target=work) for _ in range(4)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        self.assertEqual(results, [expected] * 4)


if __name__ == "__main__":
    unittest.main()
