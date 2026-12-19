---
name: contract-extract
description: "借款合同关键信息提取：文本层优先，扫描件用本地内嵌 PP-OCRv6（纯 Rust ONNX 推理）；提取借款人/出借人/金额大小写/利率/期限/日期/用途/担保并校验缺失字段，输出人工复核表。首版只做借款合同。"
version: 0.1.0
triggers: "借款合同, 合同提取, 扫描件, OCR, 借款金额, 利率, 合同期限, 担保"
business_types: ["annual", "internal-control"]
requires_tools: ["contract-extract"]
hide: false
---

# 借款合同关键信息提取

本技能由独立 Rust 可执行文件 `contract-extract` 提供，通过 JSON-RPC stdio 调用；本地运行，
不联网、不调用云 OCR 或外部 LLM，运行时不依赖 Python。

## 适用场景

- 借款合同/授信合同/借款借据的 PDF 或扫描件，需要把关键字段录入底稿；
- 需要核对合同金额、利率、期限、日期与账面/函证是否一致；
- 需要保留页码/原文片段/置信度，方便复核。

## 可用工具

| 工具 | 用途 | 何时调用 |
|---|---|---|
| `contract-extract` | PDF/图片 → 字段 + 页码 + 原文片段 + 复核表 | 用户给出合同文件、需要字段时 |

## 工作流

1. 确认合同文件、字段方案（首版 `loan_contract_v1`）、是否扫描件。
2. 默认 `ocr_mode=auto`：有文本层直接读；没有文本层才渲染 + 本地 PP-OCRv6 OCR。
3. 运行 `contract-extract`，检查“字段”页：金额/利率/起止日/借款人/出借人。
4. **逐项对原文复核**；低置信度/缺失字段列“未识别”，回到原件补。
5. 金额大小写、利率、起止日做交叉校验；与账面/函证核对后写入底稿。
6. 结果表（`result.xlsx`）与合同原件一并归档；保留源文件 SHA-256。

## 输入

- PDF（文本层或扫描件）、PNG/JPG/BMP/TIF/TIFF；
- 单份合同，默认最多 50 页；多份合同分别跑；
- 参数：`ocr_mode`（auto/text_layer_only/force_ocr）、`dpi`、`max_pages`、`min_confidence`。

## 输出

- `result.xlsx`：说明、字段、页面文本、未识别；
- `result.json`：fields（key/value/confidence/page/bbox/snippet）、pages、missing、summary；
- `seal_status` 固定“待人工确认”：OCR 无法可靠判断印章。

## 红线

- **OCR 结果必须人工复核**；金额/利率/日期不允许直接入账；
- 不把“文本层识别”当成“合同真实有效”；不判断合同合法性；
- 大小写金额不一致、日期先后矛盾、利率缺失 → 报异常，不自动修正；
- 不云 OCR、不上传合同、不调用外部 LLM；
- 印章/签字/骑缝章不做自动判断；
- 多页合同缺页/重复页要提示，不静默拼接。

## 失败处理

- 扫描件且本地 OCR 不可用（模型/运行时缺失或初始化失败）：明确报“本地 OCR 不可用”，不转云；
- 文本层为空且 `text_layer_only`：提示改用 auto/force_ocr；
- 页数超限：提示拆分合同；
- 字段缺失：列“未识别”，不猜；
- 金额/日期格式异常：保留原文，标注“需人工确认”；
- 加密/损坏 PDF、不支持的文件格式：直接报错，不尝试绕过。
