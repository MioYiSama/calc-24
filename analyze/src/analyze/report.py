from __future__ import annotations

import argparse
import ast
import math
import re
import statistics
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, Sequence

import polars as pl


REQUIRED_COLUMNS = ("source_numbers", "has_solution", "solution_count", "solutions")
_OPERATOR_RE = re.compile(r"[+\-*/]")


class AnalysisError(ValueError):
    """Raised when the input CSV cannot be analyzed safely."""


@dataclass(slots=True)
class _RowRecord:
    csv_row: int
    source_numbers: tuple[int, ...] | None
    has_solution: bool | None
    solution_count: int | None
    expressions: tuple[str, ...]
    empty_expression_tokens: int
    issues: list[str]


@dataclass(slots=True)
class _LoadedData:
    path: Path
    frame: pl.DataFrame
    rows: list[_RowRecord]
    original_columns: tuple[str, ...]


def _add_issue(issues: list[str], issue: str) -> None:
    if issue not in issues:
        issues.append(issue)


def _parse_source_numbers(value: object) -> tuple[tuple[int, ...] | None, str | None]:
    if value is None or not str(value).strip():
        return None, "source_numbers 为空"

    text = str(value).strip()
    try:
        parsed = ast.literal_eval(text)
    except (SyntaxError, ValueError):
        return None, "source_numbers 无法解析为整数列表"

    if not isinstance(parsed, (list, tuple)) or not parsed:
        return None, "source_numbers 不是非空列表"
    if any(isinstance(item, bool) or not isinstance(item, int) for item in parsed):
        return None, "source_numbers 含非整数值"
    return tuple(parsed), None


def _parse_bool(value: object) -> tuple[bool | None, str | None]:
    if value is None or not str(value).strip():
        return None, "has_solution 为空"

    normalized = str(value).strip().casefold()
    if normalized in {"true", "1", "yes", "y"}:
        return True, None
    if normalized in {"false", "0", "no", "n"}:
        return False, None
    return None, "has_solution 不是可识别的布尔值"


def _parse_nonnegative_int(value: object) -> tuple[int | None, str | None]:
    if value is None or not str(value).strip():
        return None, "solution_count 为空"

    text = str(value).strip()
    if not re.fullmatch(r"[+-]?\d+", text):
        return None, "solution_count 不是整数"
    parsed = int(text)
    if parsed < 0:
        return None, "solution_count 不能为负数"
    return parsed, None


def _parse_expressions(value: object) -> tuple[tuple[str, ...], int]:
    if value is None:
        return (), 0

    text = str(value).strip()
    if not text:
        return (), 0

    parts = text.split("|")
    expressions = tuple(part.strip() for part in parts if part.strip())
    return expressions, len(parts) - len(expressions)


def _load_csv(path: Path) -> _LoadedData:
    if not path.exists():
        raise AnalysisError(f"输入文件不存在：{path}")
    if not path.is_file():
        raise AnalysisError(f"输入路径不是文件：{path}")

    try:
        # Read as strings first. This lets the report distinguish malformed values
        # from values that Polars would silently coerce or infer differently.
        frame = pl.read_csv(path, infer_schema_length=0, try_parse_dates=False)
    except (OSError, pl.exceptions.PolarsError) as exc:
        raise AnalysisError(f"无法读取 CSV：{exc}") from exc

    original_columns = tuple(str(column) for column in frame.columns)
    normalized_columns = tuple(column.lstrip("\ufeff").strip() for column in original_columns)
    if len(set(normalized_columns)) != len(normalized_columns):
        raise AnalysisError("CSV 表头在去除 BOM/空格后出现重复列名")
    if normalized_columns != original_columns:
        frame = frame.rename(dict(zip(original_columns, normalized_columns)))

    missing_columns = [column for column in REQUIRED_COLUMNS if column not in frame.columns]
    if missing_columns:
        missing = ", ".join(missing_columns)
        raise AnalysisError(f"CSV 缺少必需列：{missing}")

    rows: list[_RowRecord] = []
    selected = frame.select(REQUIRED_COLUMNS)
    for csv_row, raw in enumerate(selected.iter_rows(named=True), start=2):
        issues: list[str] = []
        source_numbers, source_issue = _parse_source_numbers(raw["source_numbers"])
        has_solution, has_solution_issue = _parse_bool(raw["has_solution"])
        solution_count, count_issue = _parse_nonnegative_int(raw["solution_count"])
        expressions, empty_expression_tokens = _parse_expressions(raw["solutions"])

        for issue in (source_issue, has_solution_issue, count_issue):
            if issue is not None:
                _add_issue(issues, issue)
        if empty_expression_tokens:
            _add_issue(issues, "solutions 含空表达式片段")

        if source_numbers is not None:
            if source_numbers != tuple(sorted(source_numbers)):
                _add_issue(issues, "source_numbers 未按非降序排列")
            if len(set(source_numbers)) != len(source_numbers):
                _add_issue(issues, "source_numbers 含重复数字")

        if has_solution is not None and solution_count is not None:
            if has_solution != (solution_count > 0):
                _add_issue(issues, "has_solution 与 solution_count 不一致")

        if solution_count is not None:
            expression_count = len(expressions)
            if expression_count != solution_count:
                _add_issue(issues, "solution_count 与 solutions 数量不一致")
            if solution_count == 0 and expressions:
                _add_issue(issues, "solution_count 为 0 但 solutions 非空")
            if solution_count > 0 and not expressions:
                _add_issue(issues, "solution_count 大于 0 但 solutions 为空")

        if has_solution is True and not expressions:
            _add_issue(issues, "has_solution 为 true 但 solutions 为空")
        if has_solution is False and expressions:
            _add_issue(issues, "has_solution 为 false 但 solutions 非空")

        rows.append(
            _RowRecord(
                csv_row=csv_row,
                source_numbers=source_numbers,
                has_solution=has_solution,
                solution_count=solution_count,
                expressions=expressions,
                empty_expression_tokens=empty_expression_tokens,
                issues=issues,
            )
        )

    return _LoadedData(
        path=path,
        frame=frame,
        rows=rows,
        original_columns=original_columns,
    )


def _fmt_int(value: int | None) -> str:
    return "—" if value is None else f"{value:,}"


def _fmt_float(value: float | None, digits: int = 2) -> str:
    if value is None or not math.isfinite(value):
        return "—"
    return f"{value:,.{digits}f}"


def _fmt_pct(value: float | None, digits: int = 1) -> str:
    if value is None or not math.isfinite(value):
        return "—"
    return f"{value * 100:.{digits}f}%"


def _fmt_source(numbers: Iterable[int] | None) -> str:
    if numbers is None:
        return "—"
    return "[" + ", ".join(str(number) for number in numbers) + "]"


def _escape_cell(value: object) -> str:
    return str(value).replace("|", "\\|").replace("\n", " ")


def _markdown_table(headers: Sequence[str], rows: Sequence[Sequence[object]]) -> str:
    header_line = "| " + " | ".join(_escape_cell(header) for header in headers) + " |"
    separator = "| " + " | ".join("---" for _ in headers) + " |"
    body = [
        "| " + " | ".join(_escape_cell(cell) for cell in row) + " |"
        for row in rows
    ]
    return "\n".join([header_line, separator, *body])


def _linear_quantile(values: Sequence[int], quantile: float) -> float | None:
    if not values:
        return None
    ordered = sorted(values)
    position = (len(ordered) - 1) * quantile
    lower = math.floor(position)
    upper = math.ceil(position)
    if lower == upper:
        return float(ordered[lower])
    fraction = position - lower
    return ordered[lower] + (ordered[upper] - ordered[lower]) * fraction


def _mean(values: Sequence[int | float]) -> float | None:
    return float(statistics.mean(values)) if values else None


def _population_stddev(values: Sequence[int]) -> float | None:
    if not values:
        return None
    return float(statistics.pstdev(values))


def _pearson(xs: Sequence[int | float], ys: Sequence[int | float]) -> float | None:
    if len(xs) != len(ys) or len(xs) < 2:
        return None
    x_mean = statistics.mean(xs)
    y_mean = statistics.mean(ys)
    numerator = sum((x - x_mean) * (y - y_mean) for x, y in zip(xs, ys))
    x_sum = sum((x - x_mean) ** 2 for x in xs)
    y_sum = sum((y - y_mean) ** 2 for y in ys)
    denominator = math.sqrt(x_sum * y_sum)
    return numerator / denominator if denominator else None


def _raw_blank_counts(frame: pl.DataFrame) -> dict[str, int]:
    counts: dict[str, int] = {}
    for column in REQUIRED_COLUMNS:
        values = frame.get_column(column).to_list()
        counts[column] = sum(
            value is None or (isinstance(value, str) and not value.strip())
            for value in values
        )
    return counts


def _duplicate_count(values: Iterable[object]) -> tuple[int, int]:
    counts = Counter(values)
    extras = sum(count - 1 for count in counts.values() if count > 1)
    groups = sum(1 for count in counts.values() if count > 1)
    return extras, groups


def _theoretical_combination_count(rows: Sequence[_RowRecord]) -> int | None:
    source_rows = [row for row in rows if row.source_numbers is not None]
    if not source_rows:
        return None

    lengths = {len(row.source_numbers or ()) for row in source_rows}
    if len(lengths) != 1:
        return None
    count = next(iter(lengths))
    values = {
        number
        for row in source_rows
        for number in (row.source_numbers or ())
    }
    if not values or any(len(set(row.source_numbers or ())) != count for row in source_rows):
        return None
    minimum, maximum = min(values), max(values)
    domain = set(range(minimum, maximum + 1))
    if values != domain:
        return None
    if any(tuple(row.source_numbers or ()) != tuple(sorted(row.source_numbers or ())) for row in source_rows):
        return None
    return math.comb(len(domain), count)


def _number_statistics(rows: Sequence[_RowRecord]) -> list[tuple[int, int, int, float, int]]:
    grouped: dict[int, list[int]] = defaultdict(list)
    for row in rows:
        if row.source_numbers is None or row.solution_count is None:
            continue
        for number in set(row.source_numbers):
            grouped[number].append(row.solution_count)

    result: list[tuple[int, int, int, float, int]] = []
    for number in sorted(grouped):
        counts = grouped[number]
        solved = sum(count > 0 for count in counts)
        result.append((number, len(counts), solved, float(statistics.mean(counts)), max(counts)))
    return result


def _build_report(data: _LoadedData, top_n: int) -> str:
    rows = data.rows
    total_rows = len(rows)
    parsed_count_rows = [row for row in rows if row.solution_count is not None]
    source_count_rows = [
        row for row in rows if row.source_numbers is not None and row.solution_count is not None
    ]
    solved_rows = [row for row in parsed_count_rows if (row.solution_count or 0) > 0]
    unsolved_rows = [row for row in parsed_count_rows if row.solution_count == 0]
    solution_counts = [row.solution_count for row in parsed_count_rows if row.solution_count is not None]
    total_expressions = sum(len(row.expressions) for row in rows)
    expression_rows = [row for row in rows if row.expressions]

    derived_solved = len(solved_rows)
    declared_solved = sum(row.has_solution is True for row in rows)
    solve_rate = derived_solved / len(parsed_count_rows) if parsed_count_rows else None
    total_solution_count = sum(solution_counts) if solution_counts else 0

    raw_rows = [tuple(row) for row in data.frame.select(REQUIRED_COLUMNS).iter_rows()]
    duplicate_row_extras, duplicate_row_groups = _duplicate_count(raw_rows)
    source_keys = [tuple(sorted(row.source_numbers or ())) for row in source_count_rows]
    duplicate_source_extras, duplicate_source_groups = _duplicate_count(source_keys)

    source_lengths = Counter(len(row.source_numbers or ()) for row in source_count_rows)
    source_values = sorted(
        {
            number
            for row in source_count_rows
            for number in (row.source_numbers or ())
        }
    )
    source_sums = [sum(row.source_numbers or ()) for row in source_count_rows]
    count_values = [row.solution_count or 0 for row in source_count_rows]
    source_ranges = [
        max(row.source_numbers or ()) - min(row.source_numbers or ())
        for row in source_count_rows
        if row.source_numbers
    ]
    source_order_issues = sum(
        row.source_numbers is not None
        and row.source_numbers != tuple(sorted(row.source_numbers))
        for row in rows
    )
    repeat_source_rows = sum(
        row.source_numbers is not None and len(set(row.source_numbers)) != len(row.source_numbers)
        for row in rows
    )

    operator_counts = Counter(
        operator
        for row in rows
        for expression in row.expressions
        for operator in _OPERATOR_RE.findall(expression)
    )
    all_expressions = [
        expression for row in rows for expression in row.expressions
    ]
    expression_lengths = [len(expression) for expression in all_expressions]
    parenthesized_expressions = sum(
        "(" in expression or ")" in expression for expression in all_expressions
    )
    total_operators = sum(operator_counts.values())

    quality_issue_counts = Counter(
        issue for row in rows for issue in row.issues
    )
    quality_issue_examples: dict[str, list[int]] = defaultdict(list)
    for row in rows:
        for issue in row.issues:
            if len(quality_issue_examples[issue]) < 5:
                quality_issue_examples[issue].append(row.csv_row)

    count_distribution = [
        ("0（无解）", sum(count == 0 for count in solution_counts)),
        ("1–5", sum(1 <= count <= 5 for count in solution_counts)),
        ("6–10", sum(6 <= count <= 10 for count in solution_counts)),
        ("11–20", sum(11 <= count <= 20 for count in solution_counts)),
        ("21–50", sum(21 <= count <= 50 for count in solution_counts)),
        (">50", sum(count > 50 for count in solution_counts)),
    ]

    top_combinations = sorted(
        source_count_rows,
        key=lambda row: (-(row.solution_count or 0), row.source_numbers or ()),
    )[:top_n]
    hardest_solved = sorted(
        [row for row in solved_rows if row.source_numbers is not None],
        key=lambda row: (row.solution_count or 0, row.source_numbers or ()),
    )[:top_n]
    zero_examples = sorted(
        [row for row in unsolved_rows if row.source_numbers is not None],
        key=lambda row: row.source_numbers or (),
    )[:top_n]

    number_stats = _number_statistics(rows)
    theoretical_count = _theoretical_combination_count(rows)
    unique_source_count = len(set(source_keys))
    coverage = unique_source_count / theoretical_count if theoretical_count else None

    correlation = _pearson(source_sums, count_values)
    raw_blank_counts = _raw_blank_counts(data.frame)
    semantic_valid_rows = sum(
        row.source_numbers is not None
        and row.has_solution is not None
        and row.solution_count is not None
        for row in rows
    )

    lines = [
        "# solutions.csv 数据分析报告",
        "",
        "## 1. 执行摘要",
        "",
        _markdown_table(
            ("指标", "结果"),
            (
                ("数据文件", str(data.path)),
                ("文件大小", f"{data.path.stat().st_size:,} bytes"),
                ("数据行数（不含表头）", _fmt_int(total_rows)),
                ("字段解析完整行数", f"{_fmt_int(semantic_valid_rows)} / {_fmt_int(total_rows)}"),
                ("可解组合数", _fmt_int(derived_solved)),
                ("无解组合数", _fmt_int(len(unsolved_rows))),
                ("可解率（按 solution_count 推导）", _fmt_pct(solve_rate)),
                ("solution_count 合计", _fmt_int(total_solution_count)),
                ("solutions 表达式合计", _fmt_int(total_expressions)),
            ),
        ),
        "",
        "## 2. 数据结构与质量检查",
        "",
        f"原始列名：{', '.join(data.original_columns) or '（无）'}。",
        f"实际使用列：{', '.join(data.frame.columns)}。",
        "",
        _markdown_table(
            ("检查项", "结果"),
            (
                ("必需列", "全部存在" if all(column in data.frame.columns for column in REQUIRED_COLUMNS) else "缺失"),
                ("精确重复行（多出的行数）", _fmt_int(duplicate_row_extras)),
                ("出现重复的完整行组数", _fmt_int(duplicate_row_groups)),
                ("重复 source_numbers 组合（多出的行数）", _fmt_int(duplicate_source_extras)),
                ("重复 source_numbers 组合组数", _fmt_int(duplicate_source_groups)),
                ("source_numbers 非升序行数", _fmt_int(source_order_issues)),
                ("source_numbers 含重复数字行数", _fmt_int(repeat_source_rows)),
                ("声明可解行数", _fmt_int(declared_solved)),
                ("按 solution_count 推导的可解行数", _fmt_int(derived_solved)),
                ("存在校验问题的行数", _fmt_int(sum(bool(row.issues) for row in rows))),
            ),
        ),
        "",
        "### 2.1 空值与空字符串",
        "",
        _markdown_table(
            ("字段", "空值/空字符串行数", "解释"),
            tuple(
                (
                    column,
                    _fmt_int(raw_blank_counts[column]),
                    "无解行的 solutions 为空属于预期" if column == "solutions" else "应结合下方字段解析问题判断",
                )
                for column in REQUIRED_COLUMNS
            ),
        ),
        "",
        "### 2.2 字段一致性问题",
        "",
    ]

    if quality_issue_counts:
        issue_rows = [
            (
                issue,
                _fmt_int(count),
                ", ".join(str(row_number) for row_number in quality_issue_examples[issue]),
            )
            for issue, count in quality_issue_counts.most_common()
        ]
        lines.append(_markdown_table(("问题类型", "行数", "示例 CSV 行号（最多 5 个）"), issue_rows))
    else:
        lines.append("未发现字段解析、字段一致性或表达式分隔问题。")

    lines.extend(
        [
            "",
            "## 3. solution_count 描述统计",
            "",
        ]
    )
    if solution_counts:
        lines.append(
            _markdown_table(
                ("统计量", "值"),
                (
                    ("有效记录数", _fmt_int(len(solution_counts))),
                    ("最小值", _fmt_int(min(solution_counts))),
                    ("第一四分位数 Q1", _fmt_float(_linear_quantile(solution_counts, 0.25))),
                    ("中位数", _fmt_float(float(statistics.median(solution_counts)))),
                    ("平均值", _fmt_float(_mean(solution_counts))),
                    ("第三四分位数 Q3", _fmt_float(_linear_quantile(solution_counts, 0.75))),
                    ("最大值", _fmt_int(max(solution_counts))),
                    ("总体标准差", _fmt_float(_population_stddev(solution_counts))),
                ),
            )
        )
        lines.extend(
            [
                "",
                "### 3.1 解数量分布",
                "",
                _markdown_table(
                    ("solution_count 区间", "组合数", "占有效记录"),
                    tuple(
                        (
                            label,
                            _fmt_int(count),
                            _fmt_pct(count / len(solution_counts)),
                        )
                        for label, count in count_distribution
                    ),
                ),
            ]
        )
    else:
        lines.append("没有可用于统计的有效 solution_count。")

    lines.extend(
        [
            "",
            "## 4. source_numbers 结构分析",
            "",
            _markdown_table(
                ("指标", "结果"),
                (
                    ("可用于联合分析的行数", _fmt_int(len(source_count_rows))),
                    ("source_numbers 长度分布", ", ".join(f"{length} 个数字：{count} 行" for length, count in sorted(source_lengths.items())) or "—"),
                    ("数字取值范围", f"{min(source_values)} .. {max(source_values)}" if source_values else "—"),
                    ("不同数字数量", _fmt_int(len(source_values)) if source_values else "—"),
                    ("source_numbers 合计的平均值", _fmt_float(_mean(source_sums))),
                    ("单组合数字跨度的平均值", _fmt_float(_mean(source_ranges))),
                    ("理论组合数", _fmt_int(theoretical_count)),
                    ("不同组合数", _fmt_int(unique_source_count)),
                    ("组合覆盖率", _fmt_pct(coverage)),
                    ("数字和与 solution_count 的 Pearson 相关系数", _fmt_float(correlation, 3)),
                ),
            ),
            "",
            "### 4.1 各数字参与组合的表现",
            "",
        ]
    )
    if number_stats:
        lines.append(
            _markdown_table(
                ("数字", "参与组合数", "可解组合数", "可解率", "平均解数", "最高解数"),
                tuple(
                    (
                        number,
                        total,
                        solved,
                        _fmt_pct(solved / total if total else None),
                        _fmt_float(mean_count),
                        maximum,
                    )
                    for number, total, solved, mean_count, maximum in number_stats
                ),
            )
        )
    else:
        lines.append("没有可用于数字维度分析的有效记录。")

    lines.extend(["", "## 5. 重点组合", "", "### 5.1 解数量最多的组合", ""])
    if top_combinations:
        lines.append(
            _markdown_table(
                ("排名", "source_numbers", "solution_count", "表达式数量"),
                tuple(
                    (
                        rank,
                        _fmt_source(row.source_numbers),
                        row.solution_count,
                        len(row.expressions),
                    )
                    for rank, row in enumerate(top_combinations, start=1)
                ),
            )
        )
    else:
        lines.append("没有可展示的组合。")

    lines.extend(["", "### 5.2 有解但解数最少的组合", ""])
    if hardest_solved:
        lines.append(
            _markdown_table(
                ("排名", "source_numbers", "solution_count"),
                tuple(
                    (rank, _fmt_source(row.source_numbers), row.solution_count)
                    for rank, row in enumerate(hardest_solved, start=1)
                ),
            )
        )
    else:
        lines.append("没有可展示的有解组合。")

    lines.extend(["", "### 5.3 无解组合示例", ""])
    if zero_examples:
        lines.append(", ".join(_fmt_source(row.source_numbers) for row in zero_examples))
    else:
        lines.append("没有无解组合。")

    lines.extend(["", "## 6. solutions 表达式分析", ""])
    lines.append(
        _markdown_table(
            ("指标", "结果"),
            (
                ("包含表达式的记录数", _fmt_int(len(expression_rows))),
                ("表达式总数", _fmt_int(len(all_expressions))),
                ("不同表达式数量", _fmt_int(len(set(all_expressions)))),
                ("重复表达式数量（跨记录计）", _fmt_int(len(all_expressions) - len(set(all_expressions)))),
                ("每个可解组合平均表达式数", _fmt_float(total_expressions / derived_solved if derived_solved else None)),
                ("表达式平均字符数", _fmt_float(_mean(expression_lengths))),
                ("含括号表达式占比", _fmt_pct(parenthesized_expressions / len(all_expressions) if all_expressions else None)),
                ("运算符总数", _fmt_int(total_operators)),
            ),
        )
    )
    lines.extend(["", "### 6.1 运算符使用频次", ""])
    if operator_counts:
        lines.append(
            _markdown_table(
                ("运算符", "出现次数", "占全部运算符"),
                tuple(
                    (
                        operator,
                        _fmt_int(count),
                        _fmt_pct(count / total_operators if total_operators else None),
                    )
                    for operator, count in (("+", operator_counts["+"]), ("-", operator_counts["-"]), ("*", operator_counts["*"]), ("/", operator_counts["/"]))
                ),
            )
        )
    else:
        lines.append("没有可统计的运算符。")

    lines.extend(["", "## 7. 结论与行动建议", ""])
    if not rows:
        lines.append("- 文件没有数据行，无法形成业务结论。")
    else:
        if solve_rate is not None:
            if solve_rate >= 0.8:
                lines.append(f"- 可解率为 {_fmt_pct(solve_rate)}，整体可解性较高；分析重点应放在少数无解组合和解数极高组合的差异上。")
            elif solve_rate >= 0.5:
                lines.append(f"- 可解率为 {_fmt_pct(solve_rate)}，可解与无解组合并存；建议结合数字参与表现和数字和相关性定位影响因素。")
            else:
                lines.append(f"- 可解率为 {_fmt_pct(solve_rate)}，整体可解性偏低；建议优先检查输入范围、目标值与生成规则是否符合预期。")
        if top_combinations and total_solution_count:
            top = top_combinations[0]
            share = (top.solution_count or 0) / total_solution_count
            lines.append(
                f"- 解数最高的组合 {_fmt_source(top.source_numbers)} 有 {_fmt_int(top.solution_count)} 个解，占全部 solution_count 的 {_fmt_pct(share)}；分布存在明显长尾风险。"
                if share >= 0.05
                else f"- 解数最高的组合 {_fmt_source(top.source_numbers)} 有 {_fmt_int(top.solution_count)} 个解，未占据全部解数的显著份额。"
            )
        if correlation is not None:
            direction = "正相关" if correlation > 0 else "负相关" if correlation < 0 else "近似无相关"
            lines.append(f"- 数字和与 solution_count 的 Pearson 相关系数为 {_fmt_float(correlation, 3)}，呈{direction}；该结果描述相关性，不代表因果关系。")
        if theoretical_count is not None and coverage is not None:
            lines.append(f"- 组合覆盖率为 {_fmt_pct(coverage)}（{_fmt_int(unique_source_count)} / {_fmt_int(theoretical_count)}），可用于判断生成结果是否完整。")
        if quality_issue_counts:
            lines.append(f"- 发现 {_fmt_int(sum(bool(row.issues) for row in rows))} 行存在质量或一致性问题，应在下游建模前修正。")
        else:
            lines.append("- 未发现字段解析、字段一致性、重复组合或表达式分隔问题；当前文件适合直接用于后续统计。")

    lines.extend(
        [
            "",
            "## 8. 分析口径",
            "",
            "- `has_solution` 与 `solution_count` 的可解性以 `solution_count > 0` 为主口径，同时报告两者不一致的行。",
            "- `solutions` 按竖线 `|` 拆分为表达式，不执行表达式，因此不会引入任意代码执行风险。",
            "- 数字维度统计对同一组合中的重复数字只计一次；组合覆盖率仅在数字域连续、组合长度一致且无重复数字时计算。",
            "- Pearson 相关系数只用于描述 `source_numbers` 数字和与解数量的线性关系，不表示因果关系。",
        ]
    )
    return "\n".join(lines) + "\n"


def analyze_csv(path: str | Path, top_n: int = 10) -> str:
    """Read *path* and return a Markdown analysis report."""
    if top_n < 1:
        raise AnalysisError("top_n 必须大于 0")
    data = _load_csv(Path(path).expanduser())
    return _build_report(data, top_n)


def _positive_int(value: str) -> int:
    try:
        parsed = int(value)
    except ValueError as exc:
        raise argparse.ArgumentTypeError("必须是正整数") from exc
    if parsed < 1:
        raise argparse.ArgumentTypeError("必须是正整数")
    return parsed


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="analyze",
        description="对 calc-24 生成的 solutions.csv 进行数据质量、分布和表达式分析。",
    )
    parser.add_argument("csv_path", type=Path, help="待分析的 CSV 文件路径")
    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        help="可选的 Markdown 报告输出路径；同时仍会打印到终端",
    )
    parser.add_argument(
        "--top",
        type=_positive_int,
        default=10,
        help="重点组合展示数量（默认：10）",
    )
    parser.add_argument("--version", action="version", version="analyze 0.1.0")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    csv_path = args.csv_path.expanduser()
    output_path = args.output.expanduser() if args.output is not None else None

    try:
        if output_path is not None and output_path.resolve() == csv_path.resolve():
            raise AnalysisError("--output 不能覆盖输入 CSV 文件")
        report = analyze_csv(csv_path, top_n=args.top)
        if output_path is not None:
            output_path.write_text(report, encoding="utf-8")
    except (AnalysisError, OSError) as exc:
        print(f"错误：{exc}", file=sys.stderr)
        return 2

    print(report, end="")
    return 0


__all__ = ["AnalysisError", "analyze_csv", "build_parser", "main"]
