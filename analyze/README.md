# solutions.csv 分析工具

本目录提供一个基于 Polars 的命令行分析器，面向 `calc-24` 生成的
`solutions.csv`。报告使用 Markdown 输出，包含：

- 文件规模、字段解析和重复数据检查；
- `solution_count` 的均值、中位数、四分位数、标准差和分布；
- `source_numbers` 的取值范围、组合覆盖率、数字维度可解率；
- 解数最多/最少的重点组合和无解组合示例；
- 表达式数量、长度、括号比例和 `+ - * /` 运算符频次；
- 基于数据的结论、相关性说明和质量问题行号。

## 运行

在本目录执行：

```bash
uv run analyze ../solutions.csv
```

也可以使用 Python 模块入口：

```bash
uv run python -m analyze ../solutions.csv
```

将报告同时保存到文件：

```bash
uv run analyze ../solutions.csv --output solutions-report.md
```

命令行参数：

| 参数 | 说明 |
| --- | --- |
| `csv_path` | 必填，待分析的 CSV 路径 |
| `-o, --output PATH` | 可选，将 Markdown 报告保存到指定路径，同时打印到终端 |
| `--top N` | 重点组合展示数量，默认 `10` |
| `-h, --help` | 显示帮助 |
| `--version` | 显示版本 |

输入 CSV 至少需要以下四列：

```text
source_numbers,has_solution,solution_count,solutions
```

工具会把 `solutions` 按 `|` 拆分统计，但不会执行其中的表达式。