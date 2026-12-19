//! 对应 Python `tests/test_contract_core.py` 的端到端用例（文本层 PDF、扫描图片 OCR），
//! 并补充图片型 PDF 与错误路径用例。

mod common;

use std::collections::HashMap;
use std::fs;

use contract_extract::extract_pages;
use contract_extract::types::Payload;
use contract_extract::run;
use common::fixture;
use serde_json::{json, Value};
use tempfile::tempdir;

fn field_map(payload: &Payload) -> HashMap<String, Value> {
    payload
        .fields
        .iter()
        .map(|field| (field.key.clone(), field.value.clone()))
        .collect()
}

fn read_payload(dir: &std::path::Path) -> Payload {
    let text = fs::read_to_string(dir.join("result.json")).expect("result.json exists");
    serde_json::from_str(&text).expect("result.json parses")
}

#[test]
fn text_layer_pdf_end_to_end() {
    let pdf = fixture("sample_contract.pdf");
    let pages = extract_pages(&pdf, "text_layer_only", 250, 50).expect("extract text pages");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].method, "text");
    assert!(pages[0].text.contains("杭州晨曦科技有限公司"));
    assert!(!pages[0].lines.is_empty());
    assert!(pages[0].lines.iter().any(|line| line.text.contains("借款金额")));

    let temp = tempdir().unwrap();
    let out = temp.path().join("out");
    let result = run(&json!({
        "job_id": "test-contract",
        "inputs": [{"kind": "contract_file", "path": pdf.to_string_lossy()}],
        "params": {"ocr_mode": "text_layer_only"},
        "out_dir": out.to_string_lossy()
    }))
    .expect("run succeeds");
    assert_eq!(result["status"], "success");
    assert!(out.join("result.xlsx").is_file());
    assert!(out.join("result.json").is_file());
    assert_eq!(result["result_path"], out.join("result.json").to_string_lossy().as_ref());
    assert_eq!(result["outputs"][0]["kind"], "xlsx");
    assert_eq!(result["outputs"][0]["path"], "result.xlsx");
    assert_eq!(
        result["outputs"][0]["sha256"].as_str().unwrap().len(),
        64
    );

    let payload = read_payload(&out);
    let fields = field_map(&payload);
    assert_eq!(fields["amount_numeric"], json!(10_000_000.0));
    assert_eq!(fields["amount_text"], json!("壹仟万元整"));
    assert_eq!(fields["borrower"], json!("杭州晨曦科技有限公司"));
    assert_eq!(fields["annual_rate"], json!("4.35"));
    assert_eq!(fields["start_date"], json!("2025-01-01"));
    assert_eq!(fields["end_date"], json!("2026-12-31"));
    assert_eq!(fields["purpose"], json!("日常经营周转"));
    assert_eq!(payload.summary.text_pages, 1);
    assert_eq!(payload.summary.ocr_pages, 0);
    assert_eq!(payload.summary.required_missing, 0);
    assert_eq!(payload.summary.fields_found, 9);
    assert_eq!(payload.status, "success");
    assert!(payload.missing.is_empty());
    assert_eq!(payload.outputs.len(), 1);
    assert_eq!(payload.job_id, json!("test-contract"));
    assert_eq!(payload.tool, "contract-extract");

    // xlsx 可被识别为 zip（PK 头），且四个工作表由实现写入。
    let xlsx_bytes = fs::read(out.join("result.xlsx")).unwrap();
    assert_eq!(&xlsx_bytes[..2], b"PK");
}

#[test]
fn scanned_image_with_local_ocr() {
    let image = fixture("sample_contract.png");
    let temp = tempdir().unwrap();
    let out = temp.path().join("ocr-out");
    let result = run(&json!({
        "job_id": "test-contract-ocr",
        "inputs": [{"kind": "contract_file", "path": image.to_string_lossy()}],
        "params": {"ocr_mode": "force_ocr"},
        "out_dir": out.to_string_lossy()
    }))
    .expect("OCR run succeeds");
    assert_eq!(result["status"], "success");
    let payload = read_payload(&out);
    let fields = field_map(&payload);
    assert_eq!(fields["borrower"], json!("杭州晨曦科技有限公司"));
    assert_eq!(fields["lender"], json!("中国工商银行杭州分行"));
    assert_eq!(fields["amount_numeric"], json!(10_000_000.0));
    assert_eq!(fields["annual_rate"], json!("4.35"));
    assert_eq!(fields["start_date"], json!("2025-01-01"));
    assert_eq!(fields["end_date"], json!("2026-12-31"));
    assert_eq!(payload.summary.ocr_pages, 1);
    assert_eq!(payload.summary.text_pages, 0);
    assert_eq!(payload.pages[0].method, "ocr");
    assert!(!payload.pages[0].lines.is_empty());
    assert!(payload.pages[0]
        .lines
        .iter()
        .all(|line| line.score > 0.0 && line.score <= 1.0));
}

#[test]
fn image_only_pdf_renders_and_ocrs() {
    let pdf = fixture("sample_contract_scan.pdf");
    let temp = tempdir().unwrap();
    let out = temp.path().join("scan-out");
    let result = run(&json!({
        "job_id": "test-contract-scan-pdf",
        "inputs": [{"kind": "contract_file", "path": pdf.to_string_lossy()}],
        "params": {"ocr_mode": "auto"},
        "out_dir": out.to_string_lossy()
    }))
    .expect("scanned PDF run succeeds");
    assert_eq!(result["status"], "success");
    let payload = read_payload(&out);
    let fields = field_map(&payload);
    assert_eq!(fields["borrower"], json!("杭州晨曦科技有限公司"));
    assert_eq!(fields["amount_numeric"], json!(10_000_000.0));
    assert_eq!(payload.summary.pages, 1);
    assert_eq!(payload.summary.ocr_pages, 1);
    assert_eq!(payload.summary.text_pages, 0);
}

#[test]
fn run_rejects_invalid_arguments_with_business_errors() {
    let temp = tempdir().unwrap();
    let pdf = fixture("sample_contract.pdf");

    let error = run(&json!({"inputs": [], "out_dir": temp.path().to_string_lossy()}))
        .expect_err("missing contract_file input must fail");
    assert_eq!(error.to_string(), "job.inputs 需要 contract_file 输入");
    assert_eq!(error.rpc_code(), 2);

    let error = run(&json!({
        "inputs": [{"kind": "contract_file", "path": pdf.to_string_lossy()}],
        "params": {"schema": "other"},
        "out_dir": temp.path().to_string_lossy()
    }))
    .expect_err("unknown schema must fail");
    assert_eq!(error.to_string(), "暂不支持字段方案：other");
    assert_eq!(error.rpc_code(), 2);

    let error = run(&json!({
        "inputs": [{"kind": "contract_file", "path": pdf.to_string_lossy()}],
        "params": {"ocr_provider": "umiocr"},
        "out_dir": temp.path().to_string_lossy()
    }))
    .expect_err("unknown provider must fail");
    assert_eq!(error.to_string(), "暂不支持 OCR Provider：umiocr");

    let image = fixture("sample_contract.png");
    let error = run(&json!({
        "inputs": [{"kind": "contract_file", "path": image.to_string_lossy()}],
        "params": {"ocr_mode": "text_layer_only"},
        "out_dir": temp.path().to_string_lossy()
    }))
    .expect_err("image with text_layer_only must fail");
    assert_eq!(error.to_string(), "图片没有文本层；请用 auto/force_ocr");

    let defaulted = run(&json!({
        "inputs": [{"kind": "contract_file", "path": pdf.to_string_lossy()}],
        "params": {"max_pages": 0, "ocr_mode": "text_layer_only"},
        "out_dir": temp.path().to_string_lossy()
    }))
    .expect("max_pages=0 falls back to default 50");
    assert_eq!(defaulted["status"], "success");
}

#[test]
fn pdf_page_limit_is_enforced() {
    let pdf = fixture("sample_contract.pdf");
    let temp = tempdir().unwrap();
    let fits = run(&json!({
        "inputs": [{"kind": "contract_file", "path": pdf.to_string_lossy()}],
        "params": {"max_pages": 1, "ocr_mode": "text_layer_only"},
        "out_dir": temp.path().to_string_lossy()
    }))
    .expect("1 page fits max_pages=1");
    assert_eq!(fits["status"], "success");

    // 用负的上限触发超限分支（对应 Python 的 page_count > max_pages）。
    let error = run(&json!({
        "inputs": [{"kind": "contract_file", "path": pdf.to_string_lossy()}],
        "params": {"max_pages": -1, "ocr_mode": "text_layer_only"},
        "out_dir": temp.path().to_string_lossy()
    }))
    .expect_err("page count exceeds negative max_pages");
    assert_eq!(error.to_string(), "页数 1 超过上限 -1");
    let _ = error;
}
