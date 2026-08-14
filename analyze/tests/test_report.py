from __future__ import annotations

import contextlib
import io
import tempfile
import unittest
from pathlib import Path

from analyze import AnalysisError, analyze_csv, main


class AnalyzeReportTests(unittest.TestCase):
    def write_csv(self, content: str) -> Path:
        directory = Path(tempfile.mkdtemp())
        path = directory / "input.csv"
        path.write_text(content, encoding="utf-8")
        self.addCleanup(lambda: self._remove_directory(directory))
        return path

    @staticmethod
    def _remove_directory(directory: Path) -> None:
        for child in directory.iterdir():
            child.unlink()
        directory.rmdir()

    def test_report_contains_summary_and_distribution(self) -> None:
        path = self.write_csv(
            "source_numbers,has_solution,solution_count,solutions\n"
            '"[1, 2, 3, 4]",true,2,"1 + 23 | 4 * 6"\n'
            '"[1, 2]",false,0,\n'
        )

        report = analyze_csv(path, top_n=3)

        self.assertIn("未发现字段解析、字段一致性或表达式分隔问题。", report)
        self.assertIn("可解组合数 | 1", report)
        self.assertIn("0（无解）", report)
        self.assertIn("组合覆盖率", report)

    def test_report_surfaces_malformed_and_inconsistent_rows(self) -> None:
        path = self.write_csv(
            "source_numbers,has_solution,solution_count,solutions\n"
            '"[2, 1]",true,1,"2"\n'
            '"[bad]",false,1,"2"\n'
        )

        report = analyze_csv(path)

        self.assertIn("source_numbers 未按非降序排列", report)
        self.assertIn("source_numbers 无法解析为整数列表", report)
        self.assertIn("has_solution 与 solution_count 不一致", report)
        self.assertIn("存在校验问题的行数 | 2", report)

    def test_missing_required_column_raises_analysis_error(self) -> None:
        path = self.write_csv(
            "source_numbers,has_solution,solutions\n"
            '"[1, 2]",false,""\n'
        )

        with self.assertRaisesRegex(AnalysisError, "solution_count"):
            analyze_csv(path)

    def test_main_writes_report_and_returns_success(self) -> None:
        path = self.write_csv(
            "source_numbers,has_solution,solution_count,solutions\n"
            '"[1, 2]",true,1,"1 + 23"\n'
        )
        output = path.with_name("report.md")
        stdout = io.StringIO()

        with contextlib.redirect_stdout(stdout):
            result = main([str(path), "--output", str(output)])

        self.assertEqual(result, 0)
        self.assertTrue(output.exists())
        self.assertEqual(output.read_text(encoding="utf-8"), stdout.getvalue())

    def test_main_rejects_overwriting_input(self) -> None:
        path = self.write_csv(
            "source_numbers,has_solution,solution_count,solutions\n"
            '"[1, 2]",true,1,"1 + 23"\n'
        )
        original = path.read_text(encoding="utf-8")
        stderr = io.StringIO()

        with contextlib.redirect_stderr(stderr):
            result = main([str(path), "--output", str(path)])

        self.assertEqual(result, 2)
        self.assertIn("不能覆盖输入 CSV", stderr.getvalue())
        self.assertEqual(path.read_text(encoding="utf-8"), original)


if __name__ == "__main__":
    unittest.main()
