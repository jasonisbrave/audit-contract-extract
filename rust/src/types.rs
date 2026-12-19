use serde::{Deserialize, Serialize};
use serde_json::Value;

/// OCR 或文本层的一行文本。`bbox` 为 [x0, y0, x1, y1]。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LineRecord {
    pub text: String,
    pub bbox: [f64; 4],
    pub score: f64,
}

/// 单页提取结果。`method` 为 `text`（文本层）或 `ocr`（本地 OCR）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageRecord {
    pub page: u32,
    pub method: String,
    pub text: String,
    pub lines: Vec<LineRecord>,
}

impl PageRecord {
    pub fn is_text(&self) -> bool {
        self.method == "text"
    }

    pub fn is_ocr(&self) -> bool {
        self.method == "ocr"
    }
}

/// 提取出的单个字段，保持 Python 版 JSON 字段顺序与含义。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FieldRecord {
    pub key: String,
    pub label: String,
    pub value: Value,
    pub confidence: f64,
    pub page: Option<u32>,
    pub bbox: Option<[f64; 4]>,
    pub snippet: String,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MissingRecord {
    pub key: String,
    pub label: String,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OutputRecord {
    pub kind: String,
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Summary {
    pub schema: String,
    pub pages: usize,
    pub text_pages: usize,
    pub ocr_pages: usize,
    pub fields_found: usize,
    pub required_total: usize,
    pub required_missing: usize,
    pub ocr_available: bool,
}

/// result.json 的完整结构，字段顺序与原 Python 版一致。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Payload {
    pub job_id: Value,
    pub tool: String,
    pub tool_version: String,
    pub generated_at: String,
    pub status: String,
    pub inputs: Value,
    pub params: Value,
    pub pages: Vec<PageRecord>,
    pub fields: Vec<FieldRecord>,
    pub missing: Vec<MissingRecord>,
    pub summary: Summary,
    pub outputs: Vec<OutputRecord>,
}
