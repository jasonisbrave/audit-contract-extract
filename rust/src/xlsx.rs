//! result.xlsx 输出：说明 / 字段 / 页面文本 / 未识别 四个工作表。

use std::path::Path;

use rust_xlsxwriter::{Workbook, Worksheet, XlsxError};
use serde_json::Value;

use crate::core::{TOOL_ID, TOOL_NAME, TOOL_VERSION};
use crate::error::{PluginError, Result};
use crate::types::Payload;

fn write_value(worksheet: &mut Worksheet, row: u32, col: u16, value: &Value) -> std::result::Result<(), XlsxError> {
    match value {
        Value::Null => Ok(()),
        Value::Bool(flag) => worksheet.write_boolean(row, col, *flag).map(|_| ()),
        Value::Number(number) => {
            let value = number.as_f64().unwrap_or(0.0);
            worksheet.write_number(row, col, value).map(|_| ())
        }
        Value::String(text) => worksheet.write_string(row, col, text).map(|_| ()),
        other => worksheet.write_string(row, col, other.to_string()).map(|_| ()),
    }
}

fn bbox_text(bbox: &Option<[f64; 4]>) -> Option<String> {
    bbox.map(|values| {
        let parts: Vec<String> = values.iter().map(|value| format!("{value:?}")).collect();
        format!("[{}]", parts.join(", "))
    })
}

/// 写入工作簿；调用方负责创建输出目录。
pub fn write_workbook(path: &Path, payload: &Payload) -> Result<()> {
    let mut workbook = Workbook::new();

    // 说明
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("说明").map_err(xlsx_error)?;
        sheet.write_string(0, 0, "项目").map_err(xlsx_error)?;
        sheet.write_string(0, 1, "值").map_err(xlsx_error)?;
        let params_text = serde_json::to_string(&payload.params)
            .map_err(|error| PluginError::internal(format!("序列化 params 失败：{error}")))?;
        let inputs_text = serde_json::to_string(&payload.inputs)
            .map_err(|error| PluginError::internal(format!("序列化 inputs 失败：{error}")))?;
        let rows = [
            ("工具", format!("{TOOL_NAME} ({TOOL_ID}) v{TOOL_VERSION}")),
            ("生成时间", payload.generated_at.clone()),
            ("参数", params_text),
            ("源文件", inputs_text),
            ("状态", payload.status.clone()),
        ];
        for (index, (name, value)) in rows.iter().enumerate() {
            let row = index as u32 + 1;
            sheet.write_string(row, 0, *name).map_err(xlsx_error)?;
            sheet.write_string(row, 1, value).map_err(xlsx_error)?;
        }
    }

    // 字段
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("字段").map_err(xlsx_error)?;
        let headers = [
            "key", "label", "value", "confidence", "page", "bbox", "snippet", "required",
        ];
        for (col, header) in headers.iter().enumerate() {
            sheet
                .write_string(0, col as u16, *header)
                .map_err(xlsx_error)?;
        }
        for (index, field) in payload.fields.iter().enumerate() {
            let row = index as u32 + 1;
            sheet
                .write_string(row, 0, field.key.as_str())
                .map_err(xlsx_error)?;
            sheet
                .write_string(row, 1, field.label.as_str())
                .map_err(xlsx_error)?;
            write_value(sheet, row, 2, &field.value).map_err(xlsx_error)?;
            sheet
                .write_number(row, 3, field.confidence)
                .map_err(xlsx_error)?;
            if let Some(page) = field.page {
                sheet
                    .write_number(row, 4, page as f64)
                    .map_err(xlsx_error)?;
            }
            if let Some(bbox) = bbox_text(&field.bbox) {
                sheet
                    .write_string(row, 5, bbox)
                    .map_err(xlsx_error)?;
            }
            sheet
                .write_string(row, 6, field.snippet.as_str())
                .map_err(xlsx_error)?;
            sheet
                .write_boolean(row, 7, field.required)
                .map_err(xlsx_error)?;
        }
    }

    // 页面文本
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("页面文本").map_err(xlsx_error)?;
        let headers = ["page", "method", "chars", "text"];
        for (col, header) in headers.iter().enumerate() {
            sheet
                .write_string(0, col as u16, *header)
                .map_err(xlsx_error)?;
        }
        for (index, page) in payload.pages.iter().enumerate() {
            let row = index as u32 + 1;
            sheet
                .write_number(row, 0, page.page as f64)
                .map_err(xlsx_error)?;
            sheet
                .write_string(row, 1, page.method.as_str())
                .map_err(xlsx_error)?;
            sheet
                .write_number(row, 2, page.text.chars().count() as f64)
                .map_err(xlsx_error)?;
            let preview: String = page.text.chars().take(2000).collect();
            sheet.write_string(row, 3, preview).map_err(xlsx_error)?;
        }
    }

    // 未识别
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("未识别").map_err(xlsx_error)?;
        let headers = ["缺失字段", "名称", "必需"];
        for (col, header) in headers.iter().enumerate() {
            sheet
                .write_string(0, col as u16, *header)
                .map_err(xlsx_error)?;
        }
        for (index, item) in payload.missing.iter().enumerate() {
            let row = index as u32 + 1;
            sheet
                .write_string(row, 0, item.key.as_str())
                .map_err(xlsx_error)?;
            sheet
                .write_string(row, 1, item.label.as_str())
                .map_err(xlsx_error)?;
            sheet
                .write_boolean(row, 2, item.required)
                .map_err(xlsx_error)?;
        }
    }

    workbook.save(path).map_err(xlsx_error)?;
    Ok(())
}

fn xlsx_error(error: XlsxError) -> PluginError {
    PluginError::internal(format!("写入 result.xlsx 失败：{error}"))
}
