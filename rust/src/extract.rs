//! 合同字段提取。规则与 Python 版 `contract_plugin.core` 保持一致。

use regex::Regex;
use serde_json::json;

use crate::types::{FieldRecord, LineRecord, PageRecord};

/// 必需字段，缺失时 status=partial。
pub const REQUIRED: [&str; 6] = [
    "borrower",
    "lender",
    "amount_numeric",
    "annual_rate",
    "start_date",
    "end_date",
];

struct SimpleFieldDef {
    key: &'static str,
    label: &'static str,
    patterns: &'static [&'static str],
    required: bool,
}

const SIMPLE_FIELDS: &[SimpleFieldDef] = &[
    SimpleFieldDef {
        key: "borrower",
        label: "借款人",
        patterns: &[r"借款人(?:（甲方）|\(甲方\))?[：:\s]*([^\n，,。；;]{2,60})"],
        required: true,
    },
    SimpleFieldDef {
        key: "lender",
        label: "出借人/贷款人",
        patterns: &[r"(?:贷款人|出借人)(?:（乙方）|\(乙方\))?[：:\s]*([^\n，,。；;]{2,60})"],
        required: true,
    },
    SimpleFieldDef {
        key: "contract_no",
        label: "合同编号",
        patterns: &[r"(?:合同编号|合同号|编号)[：:\s]*([A-Za-z0-9\-_/（）()]{3,40})"],
        required: false,
    },
    SimpleFieldDef {
        key: "annual_rate",
        label: "年利率",
        patterns: &[r"(?:年利率|利率)[：:\s]*([0-9]+(?:\.[0-9]+)?)\s*%"],
        required: true,
    },
    SimpleFieldDef {
        key: "term_text",
        label: "借款期限",
        patterns: &[r"(?:借款期限|期限)[：:\s]*([^\n]{2,60})"],
        required: false,
    },
    SimpleFieldDef {
        key: "purpose",
        label: "借款用途",
        patterns: &[r"(?:借款用途|用途)[：:\s]*([^\n]{1,80})"],
        required: false,
    },
    SimpleFieldDef {
        key: "guarantee_type",
        label: "担保方式",
        patterns: &[r"(?:担保方式|担保)[：:\s]*(保证|抵押|质押|连带责任保证|一般保证)"],
        required: false,
    },
    SimpleFieldDef {
        key: "guarantor",
        label: "担保人/保证人",
        patterns: &[r"(?:担保人|保证人)[：:\s]*([^\n，,。；;]{2,60})"],
        required: false,
    },
    SimpleFieldDef {
        key: "sign_date",
        label: "签订日期",
        patterns: &[r"(?:签订日期|签署日期|签订时间)[：:\s]*(\d{4}年\d{1,2}月\d{1,2}日|\d{4}[-/]\d{1,2}[-/]\d{1,2})"],
        required: false,
    },
];

const AMOUNT_PATTERNS: &[(&str, Option<usize>)] = &[
    (
        r"(?:借款金额|合同金额|金额)[：:\s]*(?:人民币)?\s*[（(]?\s*[￥¥]?\s*([0-9][0-9,，]*(?:\.[0-9]{1,2})?)\s*(亿元|万元|元)?",
        Some(2),
    ),
    (
        r"[￥¥]\s*([0-9][0-9,，]*(?:\.[0-9]{1,2})?)",
        None,
    ),
    (
        r"人民币\s*([0-9][0-9,，]*(?:\.[0-9]{1,2})?)\s*(亿元|万元|元)",
        Some(2),
    ),
];

const AMOUNT_TEXT_PATTERN: &str = r"(?:人民币)?\s*([壹贰叁肆伍陆柒捌玖拾佰仟万亿元圆角分整零]{4,})";
const DATE_RANGE_PATTERN: &str =
    r"自\s*(\d{4}年\d{1,2}月\d{1,2}日)\s*至\s*(\d{4}年\d{1,2}月\d{1,2}日)";

/// 把 2025年1月1日 / 2025-1-1 规范为 2025-01-01；无法识别时原样返回。
pub fn normalize_date(value: &str) -> String {
    let text = value.trim();
    let cn = Regex::new(r"^(\d{4})年(\d{1,2})月(\d{1,2})日").expect("valid date regex");
    if let Some(caps) = cn.captures(text) {
        return format!(
            "{:04}-{:02}-{:02}",
            caps[1].parse::<u32>().unwrap_or(0),
            caps[2].parse::<u32>().unwrap_or(0),
            caps[3].parse::<u32>().unwrap_or(0)
        );
    }
    let iso = Regex::new(r"^(\d{4})[-/](\d{1,2})[-/](\d{1,2})").expect("valid date regex");
    if let Some(caps) = iso.captures(text) {
        return format!(
            "{:04}-{:02}-{:02}",
            caps[1].parse::<u32>().unwrap_or(0),
            caps[2].parse::<u32>().unwrap_or(0),
            caps[3].parse::<u32>().unwrap_or(0)
        );
    }
    text.to_string()
}

fn bbox_for(page: &PageRecord, needle: &str) -> Option<[f64; 4]> {
    if needle.is_empty() {
        return None;
    }
    page.lines
        .iter()
        .find(|line| line.text.contains(needle))
        .map(|line| line.bbox)
}

/// 对应 Python `_snippet`：先用命中片段定位原文行，否则取匹配位置前后的上下文。
fn snippet(page: &PageRecord, matched: &str, match_start: usize, match_end: usize) -> String {
    let first_line = matched.lines().next().unwrap_or("");
    if !first_line.is_empty() {
        for line in &page.lines {
            if line.text.contains(first_line) {
                return line.text.chars().take(300).collect();
            }
        }
    }
    let chars: Vec<char> = page.text.chars().collect();
    let start_char = page.text[..match_start.min(page.text.len())].chars().count();
    let end_char = page.text[..match_end.min(page.text.len())].chars().count();
    let start = start_char.saturating_sub(40);
    let end = (end_char + 80).min(chars.len());
    let context: String = chars[start..end].iter().collect();
    context.replace('\n', " ").chars().take(300).collect()
}

fn simple_field(pages: &[PageRecord], def: &SimpleFieldDef) -> Option<FieldRecord> {
    for page in pages {
        for pattern in def.patterns {
            let regex = Regex::new(pattern).expect("valid field regex");
            let Some(caps) = regex.captures(&page.text) else {
                continue;
            };
            let whole = caps.get(0).expect("group 0 exists");
            let mut value = caps.get(1).expect("group 1 exists").as_str().trim().to_string();
            if matches!(def.key, "sign_date" | "start_date" | "end_date") {
                value = normalize_date(&value);
            }
            return Some(FieldRecord {
                key: def.key.to_string(),
                label: def.label.to_string(),
                value: json!(value),
                confidence: 0.9,
                page: Some(page.page),
                bbox: bbox_for(page, &value),
                snippet: snippet(page, whole.as_str(), whole.start(), whole.end()),
                required: def.required,
            });
        }
    }
    None
}

fn amount_fields(pages: &[PageRecord]) -> (Option<FieldRecord>, Option<FieldRecord>) {
    let mut numeric: Option<FieldRecord> = None;
    let mut text_value: Option<FieldRecord> = None;
    let text_regex = Regex::new(AMOUNT_TEXT_PATTERN).expect("valid amount text regex");

    for page in pages {
        if numeric.is_none() {
            for (pattern, unit_group) in AMOUNT_PATTERNS {
                let regex = Regex::new(pattern).expect("valid amount regex");
                let Some(caps) = regex.captures(&page.text) else {
                    continue;
                };
                let whole = caps.get(0).expect("group 0 exists");
                let raw = caps.get(1).expect("group 1 exists").as_str();
                let raw = raw.replace([',', '，'], "");
                let mut value = raw.parse::<f64>().unwrap_or(0.0);
                let unit = unit_group
                    .and_then(|index| caps.get(index))
                    .map(|m| m.as_str())
                    .unwrap_or("元");
                match unit {
                    "亿元" => value *= 100_000_000.0,
                    "万元" => value *= 10_000.0,
                    _ => {}
                }
                let value = (value * 100.0).round() / 100.0;
                numeric = Some(FieldRecord {
                    key: "amount_numeric".to_string(),
                    label: "借款金额（小写）".to_string(),
                    value: json!(value),
                    confidence: 0.9,
                    page: Some(page.page),
                    bbox: bbox_for(page, caps.get(1).expect("group 1 exists").as_str()),
                    snippet: snippet(page, whole.as_str(), whole.start(), whole.end()),
                    required: true,
                });
                break;
            }
        }
        if text_value.is_none() {
            if let Some(caps) = text_regex.captures(&page.text) {
                let whole = caps.get(0).expect("group 0 exists");
                let raw = caps.get(1).expect("group 1 exists").as_str().trim().to_string();
                text_value = Some(FieldRecord {
                    key: "amount_text".to_string(),
                    label: "借款金额（大写）".to_string(),
                    value: json!(raw.clone()),
                    confidence: 0.8,
                    page: Some(page.page),
                    bbox: bbox_for(page, &raw),
                    snippet: snippet(page, whole.as_str(), whole.start(), whole.end()),
                    required: false,
                });
            }
        }
        if numeric.is_some() && text_value.is_some() {
            break;
        }
    }
    (numeric, text_value)
}

fn date_fields(pages: &[PageRecord]) -> Vec<FieldRecord> {
    let regex = Regex::new(DATE_RANGE_PATTERN).expect("valid date range regex");
    for page in pages {
        let Some(caps) = regex.captures(&page.text) else {
            continue;
        };
        let whole = caps.get(0).expect("group 0 exists");
        let start_raw = caps.get(1).expect("group 1 exists").as_str();
        let end_raw = caps.get(2).expect("group 2 exists").as_str();
        let start = normalize_date(start_raw);
        let end = normalize_date(end_raw);
        return vec![
            FieldRecord {
                key: "start_date".to_string(),
                label: "借款起始日".to_string(),
                value: json!(start.clone()),
                confidence: 0.9,
                page: Some(page.page),
                bbox: bbox_for(page, start_raw),
                snippet: snippet(page, whole.as_str(), whole.start(), whole.end()),
                required: true,
            },
            FieldRecord {
                key: "end_date".to_string(),
                label: "借款到期日".to_string(),
                value: json!(end.clone()),
                confidence: 0.9,
                page: Some(page.page),
                bbox: bbox_for(page, end_raw),
                snippet: snippet(page, whole.as_str(), whole.start(), whole.end()),
                required: true,
            },
        ];
    }
    Vec::new()
}

/// 与 Python 版字段顺序一致：
/// amount_numeric, amount_text, start_date, end_date, 简单字段..., seal_status。
pub fn extract_fields(pages: &[PageRecord]) -> Vec<FieldRecord> {
    let mut fields = Vec::new();
    let (numeric, amount_text) = amount_fields(pages);
    if let Some(field) = numeric {
        fields.push(field);
    }
    if let Some(field) = amount_text {
        fields.push(field);
    }
    fields.extend(date_fields(pages));
    for def in SIMPLE_FIELDS {
        if let Some(field) = simple_field(pages, def) {
            fields.push(field);
        }
    }
    fields.push(FieldRecord {
        key: "seal_status".to_string(),
        label: "签章状态".to_string(),
        value: json!("待人工确认"),
        confidence: 0.0,
        page: None,
        bbox: None,
        snippet: "OCR/文本层无法可靠判断印章，请人工查看原件".to_string(),
        required: false,
    });
    fields
}

/// 自查样例字段，与 Python selfcheck 使用同一份文本。
pub fn sample_pages() -> Vec<PageRecord> {
    vec![PageRecord {
        page: 1,
        method: "text".to_string(),
        text: "借款合同\n\
借款人（甲方）：杭州晨曦科技有限公司\n\
贷款人（乙方）：中国工商银行杭州分行\n\
借款金额：人民币壹仟万元整（￥10,000,000.00）\n\
年利率：4.35%\n\
借款期限：自2025年1月1日至2026年12月31日\n"
            .to_string(),
        lines: Vec::<LineRecord>::new(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_page() -> PageRecord {
        let text = "借款合同\n\
借款人（甲方）：杭州晨曦科技有限公司\n\
贷款人（乙方）：中国工商银行杭州分行\n\
借款金额：人民币壹仟万元整（￥10,000,000.00）\n\
年利率：4.35%\n\
借款期限：自2025年1月1日至2026年12月31日\n\
借款用途：日常经营周转\n";
        PageRecord {
            page: 1,
            method: "text".to_string(),
            text: text.to_string(),
            lines: Vec::new(),
        }
    }

    #[test]
    fn extracts_fields_from_text() {
        let fields: std::collections::HashMap<String, serde_json::Value> =
            extract_fields(&[sample_page()])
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
    fn normalizes_dates() {
        assert_eq!(normalize_date("2025年1月1日"), "2025-01-01");
        assert_eq!(normalize_date("2025/1/1"), "2025-01-01");
        assert_eq!(normalize_date("2025-11-9"), "2025-11-09");
        assert_eq!(normalize_date("其他"), "其他");
    }

    #[test]
    fn amount_units_are_scaled() {
        let page = |text: &str| PageRecord {
            page: 1,
            method: "text".to_string(),
            text: text.to_string(),
            lines: Vec::new(),
        };
        let fields = extract_fields(&[page("借款金额：人民币100万元\n")]);
        let numeric = fields.iter().find(|f| f.key == "amount_numeric").unwrap();
        assert_eq!(numeric.value, json!(1_000_000.0));

        let fields = extract_fields(&[page("借款金额：￥1.5亿元\n")]);
        let numeric = fields.iter().find(|f| f.key == "amount_numeric").unwrap();
        assert_eq!(numeric.value, json!(150_000_000.0));
    }

    #[test]
    fn extracts_simple_and_date_fields() {
        let text = "合同编号：HT-2025/001\n\
年利率：4.35%\n\
担保方式：连带责任保证\n\
保证人：张三\n\
签订日期：2025年3月5日\n\
借款期限：12个月\n";
        let page = PageRecord {
            page: 1,
            method: "text".to_string(),
            text: text.to_string(),
            lines: Vec::new(),
        };
        let fields: std::collections::HashMap<String, serde_json::Value> =
            extract_fields(&[page]).into_iter().map(|f| (f.key, f.value)).collect();
        assert_eq!(fields["contract_no"], json!("HT-2025/001"));
        assert_eq!(fields["guarantee_type"], json!("连带责任保证"));
        assert_eq!(fields["guarantor"], json!("张三"));
        assert_eq!(fields["sign_date"], json!("2025-03-05"));
        assert_eq!(fields["term_text"], json!("12个月"));
    }

    #[test]
    fn seal_status_is_always_pending_manual_review() {
        let fields = extract_fields(&[]);
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].key, "seal_status");
        assert_eq!(fields[0].value, json!("待人工确认"));
    }
}
