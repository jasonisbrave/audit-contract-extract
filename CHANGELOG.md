# Changelog

## 未发布

- 新增独立 Rust 实现：`rust/` Cargo 项目，二进制 `contract-extract`，实现
  describe/selfcheck/run/shutdown JSON-RPC 协议与 result.json/result.xlsx 输出。
- PDF 文本层解析与渲染改为纯 Rust；扫描件 OCR 改为内嵌 PP-OCRv6 small 模型的纯 Rust
  ONNX 推理，不依赖 Python。
- `plugin.json` 的 `entry` 指向 `rust\target\release\contract-extract.exe`。
- README/SKILL 改为独立运行说明。

## 0.1.0

