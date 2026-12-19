//! 工具实现：describe / selfcheck / run（业务语义与 Python 版保持一致）。

use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use chrono::Local;
use serde::Serialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::error::{PluginError, Result};
use crate::extract::{extract_fields, sample_pages, REQUIRED};
use crate::ocr::{
    extract_pages, ocr_available, OCR_ENGINE_NAME, OCR_MODEL_NAME, OCR_PROVIDER,
};
use crate::types::{
    FieldRecord, MissingRecord, OutputRecord, PageRecord, Payload, Summary,
};
use crate::xlsx::write_workbook;

pub const TOOL_ID: &str = "contract-extract";
pub const TOOL_NAME: &str = "借款合同关键信息提取";
pub const TOOL_VERSION: &str = "0.1.0";

fn params_description() -> Value {
    json!([
        {
            "name": "schema",
            "label": "字段方案",
            "desc": "当前支持 loan_contract_v1",
            "type": "enum",
            "options": ["loan_contract_v1"],
            "required": false
        },
        {
            "name": "ocr_mode",
            "label": "OCR 模式",
            "desc": "auto=文本层优先；text_layer_only=只读文本层；force_ocr=强制 OCR",
            "type": "enum",
            "options": ["auto", "text_layer_only", "force_ocr"],
            "required": false
        },
        {
            "name": "ocr_provider",
            "label": "OCR Provider",
            "desc": "兼容值 rapidocr（本地 PP-OCRv6 ONNX 纯 Rust 推理）；预留 umiocr/paddleocr",
            "type": "enum",
            "options": ["rapidocr"],
            "required": false
        },
        {
            "name": "dpi",
            "label": "渲染 DPI",
            "desc": "扫描件渲染分辨率，默认 250",
            "type": "integer",
            "required": false
        },
        {
            "name": "max_pages",
            "label": "最大页数",
            "desc": "默认 50",
            "type": "integer",
            "required": false
        },
        {
            "name": "min_confidence",
            "label": "低置信度阈值",
            "desc": "默认 0.6；低于此值标红",
            "type": "number",
            "required": false
        }
    ])
}

pub fn describe() -> Value {
    json!({
        "id": TOOL_ID,
        "name": TOOL_NAME,
        "version": TOOL_VERSION,
        "input_kinds": ["contract_file"],
        "params": params_description(),
        "outputs": ["result.xlsx", "result.json"],
        "network": "none",
        "ocr_available": ocr_available()
    })
}

pub fn selfcheck() -> Value {
    let mut checks: Vec<Value> = Vec::new();
    checks.push(json!({
        "name": "pdf_engine",
        "ok": true,
        "engine": "pdf-inspector + hayro（纯 Rust 文本层/渲染）",
        "optional": false
    }));
    checks.push(json!({
        "name": "ocr_engine",
        "ok": ocr_available(),
        "optional": true,
        "provider": OCR_PROVIDER,
        "engine": OCR_ENGINE_NAME,
        "models": OCR_MODEL_NAME,
        "bundled": true,
        "network": "none",
        "python_dependency": false
    }));
    let sample_fields: Vec<FieldRecord> = extract_fields(&sample_pages());
    let field_map = sample_fields
        .iter()
        .map(|field| (field.key.clone(), field.value.clone()))
        .collect::<Map<String, Value>>();
    let ok = field_map.get("borrower") == Some(&json!("杭州晨曦科技有限公司"))
        && field_map.get("lender") == Some(&json!("中国工商银行杭州分行"))
        && field_map.get("amount_numeric") == Some(&json!(10_000_000.0))
        && field_map.get("annual_rate") == Some(&json!("4.35"))
        && field_map.get("start_date") == Some(&json!("2025-01-01"));
    checks.push(json!({
        "name": "field_sample",
        "ok": ok,
        "fields": field_map
    }));
    let all_ok = checks
        .iter()
        .all(|check| check.get("optional").and_then(Value::as_bool) == Some(true)
            || check.get("ok").and_then(Value::as_bool) == Some(true));
    json!({"ok": all_ok, "checks": checks})
}

fn value_to_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(if *flag { "True" } else { "False" }.to_string()),
        _ => None,
    }
}

fn string_param(params: &Map<String, Value>, key: &str, default: &str) -> String {
    match params.get(key) {
        None | Some(Value::Null) => default.to_string(),
        Some(Value::String(text)) if text.is_empty() => default.to_string(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => value_to_text(other).unwrap_or_default(),
    }
}

fn int_param(params: &Map<String, Value>, key: &str, default: i64) -> Result<i64> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(number)) => {
            let value = if let Some(integer) = number.as_i64() {
                integer
            } else if let Some(float) = number.as_f64() {
                float as i64
            } else {
                default
            };
            Ok(if value == 0 { default } else { value })
        }
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(default);
            }
            let value = trimmed
                .parse::<i64>()
                .map_err(|_| PluginError::business(format!("参数 {key} 需要整数：{text}")))?;
            Ok(if value == 0 { default } else { value })
        }
        Some(Value::Bool(flag)) => Ok(if *flag { 1 } else { default }),
        _ => Err(PluginError::business(format!("参数 {key} 需要整数"))),
    }
}

fn param_object(job: &Map<String, Value>) -> Result<Map<String, Value>> {
    match job.get("params") {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(map)) => Ok(map.clone()),
        Some(Value::Array(items)) if items.is_empty() => Ok(Map::new()),
        Some(Value::String(text)) if text.is_empty() => Ok(Map::new()),
        Some(Value::Bool(false)) => Ok(Map::new()),
        _ => Err(PluginError::business("job.params 需要对象")),
    }
}

fn inputs_array(job: &Map<String, Value>) -> Vec<Value> {
    match job.get("inputs") {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    }
}

fn missing_record(key: &str, fields: &[FieldRecord]) -> MissingRecord {
    let label = fields
        .iter()
        .find(|field| field.key == key)
        .map(|field| field.label.clone())
        .unwrap_or_else(|| key.to_string());
    MissingRecord {
        key: key.to_string(),
        label,
        required: REQUIRED.contains(&key),
    }
}

fn value_is_found(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(text) => !text.is_empty() && text != "待人工确认",
        _ => true,
    }
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)
        .map_err(|error| PluginError::internal(format!("读取 {} 失败：{error}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| PluginError::internal(format!("读取 {} 失败：{error}", path.display())))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// 写出 result.xlsx 并追加到 outputs，再写 result.json。
pub fn write_result(out_dir: &Path, payload: &mut Payload) -> Result<()> {
    std::fs::create_dir_all(out_dir).map_err(|error| {
        PluginError::internal(format!("创建输出目录 {} 失败：{error}", out_dir.display()))
    })?;
    let xlsx_path = out_dir.join("result.xlsx");
    write_workbook(&xlsx_path, payload)?;
    let digest = sha256_file(&xlsx_path)?;
    payload.outputs.push(OutputRecord {
        kind: "xlsx".to_string(),
        path: "result.xlsx".to_string(),
        sha256: digest,
    });
    let json_text = serde_json::to_string_pretty(payload)
        .map_err(|error| PluginError::internal(format!("序列化 result.json 失败：{error}")))?;
    std::fs::write(out_dir.join("result.json"), format!("{json_text}\n")).map_err(|error| {
        PluginError::internal(format!("写入 result.json 失败：{error}"))
    })?;
    Ok(())
}

#[derive(Serialize)]
struct RunResult {
    status: String,
    summary: Summary,
    result_path: String,
    outputs: Vec<OutputRecord>,
}

pub fn run(job: &Value) -> Result<Value> {
    let job_object = job
        .as_object()
        .ok_or_else(|| PluginError::business("job 需要对象"))?;
    let params = param_object(job_object)?;
    let inputs = inputs_array(job_object);

    let contract_input = inputs
        .iter()
        .find(|item| item.get("kind").and_then(Value::as_str) == Some("contract_file"))
        .ok_or_else(|| PluginError::business("job.inputs 需要 contract_file 输入"))?;
    let path_text = contract_input
        .get("path")
        .and_then(value_to_text)
        .ok_or_else(|| PluginError::business("contract_file 输入缺少 path"))?;
    let path = Path::new(&path_text);

    let schema = string_param(&params, "schema", "loan_contract_v1");
    if schema != "loan_contract_v1" {
        return Err(PluginError::business(format!("暂不支持字段方案：{schema}")));
    }
    let provider = string_param(&params, "ocr_provider", OCR_PROVIDER);
    if provider != OCR_PROVIDER {
        return Err(PluginError::business(format!(
            "暂不支持 OCR Provider：{provider}"
        )));
    }
    let ocr_mode = string_param(&params, "ocr_mode", "auto");
    let dpi_value = int_param(&params, "dpi", 250)?;
    let dpi = if dpi_value <= 0 { 1 } else { dpi_value as u32 };
    let max_pages = int_param(&params, "max_pages", 50)?;

    let pages: Vec<PageRecord> = extract_pages(path, &ocr_mode, dpi, max_pages)
        .map_err(PluginError::Business)?;
    let fields = extract_fields(&pages);
    let found: HashSet<String> = fields
        .iter()
        .filter(|field| value_is_found(&field.value))
        .map(|field| field.key.clone())
        .collect();
    let missing: Vec<MissingRecord> = REQUIRED
        .iter()
        .filter(|key| !found.contains(**key))
        .map(|key| missing_record(key, &fields))
        .collect();
    let status = if missing.is_empty() { "success" } else { "partial" };

    let summary = Summary {
        schema,
        pages: pages.len(),
        text_pages: pages.iter().filter(|page| page.is_text()).count(),
        ocr_pages: pages.iter().filter(|page| page.is_ocr()).count(),
        fields_found: found.len(),
        required_total: REQUIRED.len(),
        required_missing: missing.len(),
        ocr_available: ocr_available(),
    };
    let generated_at = Local::now()
        .fixed_offset()
        .format("%Y-%m-%dT%H:%M:%S%:z")
        .to_string();
    let params_value = Value::Object(params);
    let inputs_value = Value::Array(inputs);
    let job_id = job_object
        .get("job_id")
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));

    let mut payload = Payload {
        job_id,
        tool: TOOL_ID.to_string(),
        tool_version: TOOL_VERSION.to_string(),
        generated_at,
        status: status.to_string(),
        inputs: inputs_value,
        params: params_value,
        pages,
        fields,
        missing,
        summary: summary.clone(),
        outputs: Vec::new(),
    };

    let out_dir_text = job_object
        .get("out_dir")
        .and_then(value_to_text)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| ".".to_string());
    let out_dir = Path::new(&out_dir_text);
    write_result(out_dir, &mut payload)?;

    let result = RunResult {
        status: status.to_string(),
        summary: payload.summary.clone(),
        result_path: out_dir.join("result.json").to_string_lossy().to_string(),
        outputs: payload.outputs.clone(),
    };
    serde_json::to_value(result)
        .map_err(|error| PluginError::internal(format!("序列化 run 结果失败：{error}")))
}
