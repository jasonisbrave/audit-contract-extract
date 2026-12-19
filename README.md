# 借款合同关键信息提取（Rust 独立版）

工具 id：`contract-extract`。这是一个可独立运行的本地命令行程序，通过 JSON-RPC 2.0
（stdio，逐行 JSON）对外提供 `describe` / `selfcheck` / `run` / `shutdown` 四个方法。

输入借款合同（PDF 文本层、扫描 PDF 或 PNG/JPG/BMP/TIFF 图片），本地提取借款人、出借人、
合同金额大小写、年利率、期限、起止日、签订日期、用途、担保方式等字段，输出带页码、原文
片段、边界框和置信度的 `result.json` 与人工复核表 `result.xlsx`。不联网、不调用云 OCR、
不调用外部 LLM、运行时不依赖 Python。

## 功能

- **文本层优先**：PDF 先用纯 Rust 解析文本层（`pdf-inspector`），按行还原文本与 bbox。
- **扫描件本地 OCR**：文本层不足 40 字符的页、图片文件与图片型 PDF，使用 `hayro` 纯 Rust
  渲染为图片，再交给内嵌的 PP-OCRv6 small 模型做检测与识别（`pure-onnx-ocr` / tract
  纯 Rust ONNX 推理）。无 C/C++ 动态库、无 Python、无网络依赖。
- **字段抽取**（`loan_contract_v1`）：
  - 借款金额（小写）与借款金额（大写，中文数字）；
  - 借款起始日 / 到期日（`自…至…`、中文日期与 `YYYY-MM-DD` / `YYYY/M/D` 规范化）；
  - 借款人、出借人/贷款人、合同编号、年利率、借款期限、借款用途、担保方式、担保人、签订日期；
  - `seal_status` 固定输出 `待人工确认`，不自动判断印章/签字。
- **缺失与状态**：必需字段为借款人、出借人、金额小写、年利率、起止日；缺失字段写入
  `missing`，`status` 为 `partial`，全部找到为 `success`。
- **OCR 模式**：`auto`（默认，文本层优先）、`text_layer_only`（只读文本层，不足则报错）、
  `force_ocr`（强制 OCR）。
- **范围限制**：默认最多 50 页（`max_pages` 可调），单份合同一次运行。

## 构建与运行

环境要求：Rust 1.92+（`cargo`、`rustc`）。OCR 模型已随仓库放在 `rust/models/ppocrv6/`
并通过 `include_bytes!` 编进二进制，首次构建只需从 crates.io 下载 Rust 依赖。

```powershell
cd rust
cargo test
cargo build --release
```

构建产物为 `rust\target\release\contract-extract.exe`（`plugin.json` 的 `entry` 指向它）。

运行（在仓库根目录；stdin 每行一条 JSON-RPC 请求）：

```powershell
# Windows PowerShell 7；示例请求见 examples/requests.jsonl
Get-Content -Encoding utf8 examples/requests.jsonl | .\rust\target\release\contract-extract.exe

# 也可用 cmd 管道读取 UTF-8 请求文件
cmd /c "type examples\requests.jsonl | rust\target\release\contract-extract.exe"
```

示例 `run` 请求：

```json
{"jsonrpc":"2.0","id":1,"method":"run","params":{"job":{"job_id":"demo","inputs":[{"kind":"contract_file","path":"rust/tests/fixtures/sample_contract.pdf"}],"params":{"ocr_mode":"auto"},"out_dir":"rust/target/demo-out"}}}
```

运行后 `result.json` 的路径由响应中的 `result_path` 给出，同目录生成 `result.xlsx`。

## JSON-RPC 接口

| 方法 | 说明 |
|---|---|
| `describe` | 返回 `id/name/version/input_kinds/params/outputs/network/ocr_available` |
| `selfcheck` | 返回 `{ok, checks}`；检查 PDF 引擎、OCR 引擎与字段样例 |
| `run` | `params.job` 必填；返回 `status/summary/result_path/outputs` |
| `shutdown` | 返回 `{"ok": true}` 后退出进程 |

错误码沿用原契约：解析失败 `-32700`，`run` 缺少 `params.job` 为 `-32602`，未知方法
`-32601`；业务校验失败（不支持的字段方案/OCR Provider、文件格式、页数超限、文本层不足、
OCR 不可用等）为 `2`（`data: null`）；内部错误为 `-32603`。

### run 参数

| 参数 | 说明 |
|---|---|
| `schema` | 仅支持 `loan_contract_v1` |
| `ocr_mode` | `auto`（默认）/ `text_layer_only` / `force_ocr` |
| `ocr_provider` | 兼容值为 `rapidocr`（本地 PP-OCRv6 纯 Rust 推理）；其他值报错 |
| `dpi` | 扫描页渲染 DPI，默认 250 |
| `max_pages` | PDF 最大页数，默认 50 |
| `min_confidence` | 低置信度阈值参数（保留契约字段） |

## 输出

### result.json

结构与原 Python 版保持一致：

```json
{
  "job_id": "demo",
  "tool": "contract-extract",
  "tool_version": "0.1.0",
  "generated_at": "2026-12-19T19:00:00+08:00",
  "status": "success",
  "inputs": [{"kind": "contract_file", "path": "..."}],
  "params": {"ocr_mode": "auto"},
  "pages": [{"page": 1, "method": "text", "text": "...", "lines": [{"text": "...", "bbox": [x0, y0, x1, y1], "score": 1.0}]}],
  "fields": [{"key": "borrower", "label": "借款人", "value": "...", "confidence": 0.9, "page": 1, "bbox": [x0, y0, x1, y1], "snippet": "...", "required": true}],
  "missing": [{"key": "end_date", "label": "end_date", "required": true}],
  "summary": {"schema": "loan_contract_v1", "pages": 1, "text_pages": 1, "ocr_pages": 0, "fields_found": 9, "required_total": 6, "required_missing": 0, "ocr_available": true},
  "outputs": [{"kind": "xlsx", "path": "result.xlsx", "sha256": "..."}]
}
```

- `fields[].value` 对金额小写为数字，其余为字符串；字段顺序固定为金额小写、金额大写、
  起始日、到期日、简单字段（借款人、出借人、合同编号、年利率、期限、用途、担保方式、
  担保人、签订日期）、签章状态。
- 置信度沿用原文规则：通用字段 `0.9`、金额大写 `0.8`、签章状态 `0.0`；OCR 行级置信度
  记录在 `pages[].lines[].score`。
- `outputs[0].sha256` 是生成的 `result.xlsx` 的 SHA-256。

### result.xlsx

四个工作表：`说明`（工具、生成时间、参数、源文件、状态）、`字段`（字段全量）、
`页面文本`（页码、方式、字符数、前 2000 字）、`未识别`（缺失字段清单）。

## OCR 支持边界与依赖

- **实现**：`pure-onnx-ocr 0.3.2`（tract 纯 Rust ONNX 推理）+ 内嵌 PP-OCRv6 small
  检测/识别 ONNX 模型与字符字典（`rust/models/ppocrv6/`，约 31 MB）。模型来源与许可见
  `rust/models/ppocrv6/README.md`。`selfcheck` 的 `ocr_engine` 检查会如实报告引擎、模型、
  `bundled: true`、`network: none`、`python_dependency: false`。
- **没有隐藏 Python 依赖**：Rust 进程不调用 Python，也不读取 Python 安装或模型缓存。
- **不可用时**：若二进制未编入模型或引擎初始化失败，`selfcheck` 报告不通过，`run` 在需要
  OCR 的页/图片上返回明确的“本地 OCR 不可用/初始化失败”错误，不会静默跳过扫描件。
- **能力边界**：
  - 未内置方向分类模型；严重旋转、倒置的扫描件 OCR 可能降级，建议人工提供正向图片。
  - 印章、签字、骑缝章、手写体、模糊/低分辨率扫描不保证识别，`seal_status` 固定待人工确认；
  - OCR 结果必须人工对照原件复核，不自动修正金额/利率/日期，也不判断合同真实性或合法性；
  - 加密 PDF、损坏 PDF 或文本层编码异常的 PDF 可能解析失败并返回错误；
  - 支持的图片格式为 PNG/JPG/JPEG/BMP/TIF/TIFF；多页 TIFF 仅按首帧处理。
- **离线**：运行时 `network: none`，不上传合同、不访问网络。

## 测试

Rust 单元/集成测试覆盖原 Python 用例的对应场景：

- `rust/src/extract.rs`：字段抽取、日期规范化、金额单位换算、字段顺序与签章状态；
- `rust/tests/field_extraction.rs`：对应 `test_extract_fields_from_text`；
- `rust/tests/end_to_end.rs`：文本层 PDF 端到端、扫描图片 OCR（对应
  `test_scanned_image_with_rapidocr`）、图片型 PDF 渲染 + OCR、错误参数路径；
- `rust/tests/rpc.rs`：启动真实二进制验证 describe/selfcheck/run/shutdown、解析错误、
  未知方法、业务错误码与生成文件。

```powershell
cd rust
cargo test
```

测试样例均为合成合同（公司、金额、日期均为虚构），位于 `rust/tests/fixtures/`，不含真实
客户或凭据数据。

## 目录结构

```text
plugin.json                 # 插件描述，entry 指向 Rust 发布二进制
SKILL.md                    # 技能使用说明
rust/                       # Rust 独立实现
  Cargo.toml / Cargo.lock
  src/                      # JSON-RPC、字段抽取、PDF/OCR、xlsx 输出
  models/ppocrv6/           # 内嵌 PP-OCRv6 small 模型与字典
  tests/                    # 集成测试与合成样例
examples/requests.jsonl     # JSON-RPC 示例请求
src/、tests/、pyproject.toml # 原 Python 实现，仅作历史参考，运行时不依赖
```
