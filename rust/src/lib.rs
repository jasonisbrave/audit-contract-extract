//! 借款合同关键信息提取（独立 Rust 实现）。
//!
//! - 协议：JSON-RPC 2.0 over stdio（describe / selfcheck / run / shutdown）
//! - 读取：PDF 文本层优先；扫描页/图片走本地纯 Rust OCR（内嵌 PP-OCRv6 small 模型）
//! - 输出：result.json + result.xlsx，字段语义与原 Python 版保持一致

pub mod core;
pub mod error;
pub mod extract;
pub mod ocr;
pub mod rpc;
pub mod types;
pub mod xlsx;

pub use core::{describe, run, selfcheck};
pub use extract::extract_fields;
pub use ocr::extract_pages;
