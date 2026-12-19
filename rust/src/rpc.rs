//! JSON-RPC 2.0 over stdio：describe / selfcheck / run / shutdown。

use std::io::{self, BufRead, Write};

use serde_json::{json, Map, Value};

use crate::core::{describe, run, selfcheck, TOOL_ID};

#[derive(Debug)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    /// Some(Value::Null) 输出 `"data": null`（与原 Python 版 RpcError 一致）；
    /// None 则不带 data 字段（对应未预期异常）。
    pub data: Option<Value>,
}

impl RpcError {
    fn new(code: i64, message: impl Into<String>, data: Option<Value>) -> Self {
        Self {
            code,
            message: message.into(),
            data,
        }
    }
}

/// 处理单个方法调用。与 Python `handle` 的分支与错误码保持一致。
pub fn handle(method: &str, params: &Value) -> std::result::Result<Value, RpcError> {
    match method {
        "describe" => Ok(describe()),
        "selfcheck" => Ok(selfcheck()),
        "run" => {
            let job = params
                .get("job")
                .filter(|value| value.is_object())
                .ok_or_else(|| {
                    RpcError::new(-32602, "run 需要 params.job 对象", Some(Value::Null))
                })?;
            match run(job) {
                Ok(result) => Ok(result),
                Err(error) => {
                    let code = error.rpc_code();
                    let data = if code == 2 { Some(Value::Null) } else { None };
                    Err(RpcError::new(code, error.to_string(), data))
                }
            }
        }
        "shutdown" => Ok(json!({"ok": true})),
        other => Err(RpcError::new(
            -32601,
            format!("unknown method: {other}"),
            Some(Value::Null),
        )),
    }
}

fn error_response(id: Value, error: RpcError) -> Value {
    let mut error_object = Map::new();
    error_object.insert("code".to_string(), json!(error.code));
    error_object.insert("message".to_string(), json!(error.message));
    if let Some(data) = error.data {
        error_object.insert("data".to_string(), data);
    }
    let mut response = Map::new();
    response.insert("jsonrpc".to_string(), json!("2.0"));
    response.insert("id".to_string(), id);
    response.insert("error".to_string(), Value::Object(error_object));
    Value::Object(response)
}

fn success_response(id: Value, result: Value) -> Value {
    let mut response = Map::new();
    response.insert("jsonrpc".to_string(), json!("2.0"));
    response.insert("id".to_string(), id);
    response.insert("result".to_string(), result);
    Value::Object(response)
}

fn write_message(out: &mut dyn Write, message: &Value) -> io::Result<()> {
    let text = serde_json::to_string(message)
        .map_err(|error| io::Error::new(io::ErrorKind::Other, error))?;
    out.write_all(text.as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

fn handle_line(line: &str) -> (Value, bool) {
    let request: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => {
            let response = error_response(
                Value::Null,
                RpcError::new(-32700, "parse error", None),
            );
            return (response, false);
        }
    };
    if !request.is_object() {
        let response = error_response(
            Value::Null,
            RpcError::new(-32600, "invalid request", None),
        );
        return (response, false);
    }
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    let response = match handle(&method, &params) {
        Ok(result) => success_response(id, result),
        Err(error) => error_response(id, error),
    };
    (response, method == "shutdown")
}

/// 从 stdin 逐行读取 JSON-RPC 请求并写回 stdout；遇到 shutdown 或 EOF 退出。
pub fn serve() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let read = reader.read_until(b'\n', &mut buffer)?;
        if read == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&buffer);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (response, should_stop) = handle_line(line);
        if let Err(error) = write_message(&mut writer, &response) {
            eprintln!("{TOOL_ID}: 写 stdout 失败：{error}");
            break;
        }
        if should_stop {
            break;
        }
    }
    Ok(())
}
