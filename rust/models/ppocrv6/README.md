# 本地 OCR 模型

本目录随仓库分发 PP-OCRv6 small 的检测/识别 ONNX 模型与字符字典，供 Rust 程序通过
`pure-onnx-ocr`（tract 纯 Rust ONNX 推理）内嵌使用，运行时不联网、不依赖 Python。

| 文件 | 来源 | SHA-256 |
|---|---|---|
| `PP-OCRv6_det_small.onnx` | PaddleOCR PP-OCRv6 small 检测模型（RapidOCR v3.10.0 分发包内同名文件） | `090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f` |
| `PP-OCRv6_rec_small.onnx` | PaddleOCR PP-OCRv6 small 识别模型（RapidOCR v3.10.0 分发包内同名文件） | `6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884` |
| `ch_dict.txt` | 从识别模型 ONNX 元数据 `character` 字段导出的字符表（18708 个字符） | 见文件 |

- 模型来源与许可：PaddleOCR（Apache-2.0），RapidOCR 分发（Apache-2.0）。
  上游参考：<https://github.com/PaddlePaddle/PaddleOCR>、<https://github.com/RapidAI/RapidOCR>。
- 上游模型下载地址（供核对，无需在构建时访问）：
  - <https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/det/PP-OCRv6_det_small.onnx>
  - <https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/rec/PP-OCRv6_rec_small.onnx>

这些文件通过 `include_bytes!` / `include_str!` 编译进二进制，替换模型后需要重新
`cargo build --release`。
