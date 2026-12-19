//! 对应 Python `tests/test_contract_core.py::test_extract_fields_from_text`。

use std::collections::HashMap;

use contract_extract::extract_fields;
use contract_extract::types::{LineRecord, PageRecord};
use serde_json::{json, Value};

const SAMPLE: &str = "借款合同\n\
借款人（甲方）：杭州晨曦科技有限公司\n\
贷款人（乙方）：中国工商银行杭州分行\n\
借款金额：人民币壹仟万元整（￥10,000,000.00）\n\
年利率：4.35%\n\
借款期限：自2025年1月1日至2026年12月31日\n\
借款用途：日常经营周转\n";

fn sample_page() -> PageRecord {
    PageRecord {
        page: 1,
        method: "text".to_string(),
        text: SAMPLE.to_string(),
        lines: Vec::new(),
    }
}

#[test]
fn extract_fields_from_text() {
    let fields: HashMap<String, Value> = extract_fields(&[sample_page()])
        .into_iter()
        .map(|item| (item.key, item.value))
        .collect();
    assert_eq!(fields["borrower"], json!("杭州晨曦科技有限公司"));
    assert_eq!(fields["lender"], json!("中国工商银行杭州分行"));
    assert_eq!(fields["amount_numeric"], json!(10_000_000.0));
    assert_eq!(fields["amount_text"], json!("壹仟万元整"));
    assert_eq!(fields["annual_rate"], json!("4.35"));
    assert_eq!(fields["start_date"], json!("2025-01-01"));
    assert_eq!(fields["end_date"], json!("2026-12-31"));
    assert_eq!(fields["purpose"], json!("日常经营周转"));
}

#[test]
fn field_records_keep_contract_shape_and_order() {
    let fields = extract_fields(&[sample_page()]);
    let keys: Vec<&str> = fields.iter().map(|field| field.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "amount_numeric",
            "amount_text",
            "start_date",
            "end_date",
            "borrower",
            "lender",
            "annual_rate",
            "term_text",
            "purpose",
            "seal_status",
        ]
    );
    let value = serde_json::to_value(&fields).expect("fields serialize");
    let first = &value[0];
    assert_eq!(first["key"], "amount_numeric");
    assert_eq!(first["label"], "借款金额（小写）");
    assert_eq!(first["value"], 10_000_000.0);
    assert_eq!(first["confidence"], 0.9);
    assert_eq!(first["page"], 1);
    assert_eq!(first["required"], true);
    assert!(first["bbox"].is_null());
    let last = &value[value.as_array().unwrap().len() - 1];
    assert_eq!(last["key"], "seal_status");
    assert_eq!(last["value"], "待人工确认");
    assert_eq!(last["confidence"], 0.0);
    assert!(last["page"].is_null());
    assert!(last["bbox"].is_null());
    assert_eq!(last["required"], false);
}

#[test]
fn bbox_and_snippet_follow_matching_line() {
    let we = "借款人（甲方）：杭州晨曦科技有限公司".to_string();
    let page = PageRecord {
        page: 1,
        method: "text".to_string(),
        text: SAMPLE.to_string(),
        lines: vec![LineRecord {
            text: we.clone(),
            bbox: [10.0, 20.0, 300.0, 40.0],
            score: 1.0,
        }],
    };
    let fields = extract_fields(&[page]);
    let borrower = fields.iter().find(|f| f.key == "borrower").unwrap();
    assert_eq!(borrower.bbox, Some([10.0, 20.0, 300.0, 40.0]));
    assert_eq!(borrower.snippet, we);
}

#[test]
fn date_and_guarantee_variants() {
    let text = "合同编号：HT-2025/001\n\
签订时间：2025-3-5\n\
担保方式：抵押\n\
担保人：某某担保有限公司\n\
借款期限：24个月\n";
    let page = PageRecord {
        page: 2,
        method: "text".to_string(),
        text: text.to_string(),
        lines: Vec::new(),
    };
    let fields: HashMap<String, Value> = extract_fields(&[page])
        .into_iter()
        .map(|item| (item.key, item.value))
        .collect();
    assert_eq!(fields["contract_no"], json!("HT-2025/001"));
    assert_eq!(fields["sign_date"], json!("2025-03-05"));
    assert_eq!(fields["guarantee_type"], json!("抵押"));
    assert_eq!(fields["guarantor"], json!("某某担保有限公司"));
    assert_eq!(fields["term_text"], json!("24个月"));
}
