//! JSON-RPC stdio 协议集成测试：启动构建出的 `contract-extract` 二进制。

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

use common::fixture;
use tempfile::tempdir;

#[test]
fn jsonrpc_describe_selfcheck_run_shutdown() {
    let temp = tempdir().unwrap();
    let out = temp.path().join("rpc-out");
    let pdf = fixture("sample_contract.pdf");
    let bin = env!("CARGO_BIN_EXE_contract-extract");

    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn contract-extract");

    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"describe"}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":2,"method":"selfcheck"}"#.to_string(),
        "{not json".to_string(),
        r#"{"jsonrpc":"2.0","id":3,"method":"unknown"}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":4,"method":"run"}"#.to_string(),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "run",
            "params": {
                "job": {
                    "job_id": "rpc-contract",
                    "inputs": [{"kind": "contract_file", "path": pdf.to_string_lossy()}],
                    "params": {"ocr_mode": "text_layer_only"},
                    "out_dir": out.to_string_lossy()
                }
            }
        })
        .to_string(),
        r#"{"jsonrpc":"2.0","id":6,"method":"run","params":{"job":{"inputs":[{"kind":"contract_file","path":"x.pdf"}],"params":{"schema":"bad"},"out_dir":"ignored"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":7,"method":"shutdown"}"#.to_string(),
    ];
    {
        let stdin = child.stdin.as_mut().expect("stdin piped");
        for request in &requests {
            writeln!(stdin, "{request}").unwrap();
        }
    }
    drop(child.stdin.take());
    let output = child.wait_with_output().expect("wait contract-extract");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("stdout utf-8");
    let responses: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("response is valid json"))
        .collect();
    assert_eq!(responses.len(), requests.len());

    // describe
    assert_eq!(responses[0]["jsonrpc"], "2.0");
    assert_eq!(responses[0]["id"], 1);
    let describe = &responses[0]["result"];
    assert_eq!(describe["id"], "contract-extract");
    assert_eq!(describe["name"], "借款合同关键信息提取");
    assert_eq!(describe["version"], "0.1.0");
    assert_eq!(describe["input_kinds"], serde_json::json!(["contract_file"]));
    assert_eq!(describe["outputs"], serde_json::json!(["result.xlsx", "result.json"]));
    assert_eq!(describe["network"], "none");
    assert_eq!(describe["ocr_available"], true);
    let params = describe["params"].as_array().unwrap();
    let names: Vec<&str> = params.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        vec![
            "schema", "ocr_mode", "ocr_provider", "dpi", "max_pages", "min_confidence"
        ]
    );

    // selfcheck
    let selfcheck = &responses[1]["result"];
    assert_eq!(selfcheck["ok"], true);
    let checks = selfcheck["checks"].as_array().unwrap();
    assert!(checks.iter().any(|c| c["name"] == "field_sample" && c["ok"] == true));
    let ocr = checks.iter().find(|c| c["name"] == "ocr_engine").unwrap();
    assert_eq!(ocr["optional"], true);
    assert_eq!(ocr["ok"], true);
    assert_eq!(ocr["python_dependency"], false);
    assert!(ocr["engine"].as_str().unwrap().contains("pure-onnx-ocr"));

    // parse error
    assert_eq!(responses[2]["id"], serde_json::Value::Null);
    assert_eq!(responses[2]["error"]["code"], -32700);
    assert_eq!(responses[2]["error"]["message"], "parse error");

    // unknown method
    assert_eq!(responses[3]["id"], 3);
    assert_eq!(responses[3]["error"]["code"], -32601);
    assert_eq!(responses[3]["error"]["message"], "unknown method: unknown");
    assert!(responses[3]["error"].get("data").is_some());

    // missing params.job
    assert_eq!(responses[4]["id"], 4);
    assert_eq!(responses[4]["error"]["code"], -32602);
    assert_eq!(responses[4]["error"]["message"], "run 需要 params.job 对象");

    // run success
    assert_eq!(responses[5]["id"], 5);
    let run_result = &responses[5]["result"];
    assert_eq!(run_result["status"], "success");
    assert_eq!(run_result["summary"]["text_pages"], 1);
    assert_eq!(run_result["summary"]["required_missing"], 0);
    assert_eq!(
        run_result["result_path"],
        out.join("result.json").to_string_lossy().as_ref()
    );
    assert!(out.join("result.json").is_file());
    assert!(out.join("result.xlsx").is_file());

    // business error -> code 2 with data null
    assert_eq!(responses[6]["id"], 6);
    assert_eq!(responses[6]["error"]["code"], 2);
    assert_eq!(
        responses[6]["error"]["message"],
        "暂不支持字段方案：bad"
    );
    assert!(responses[6]["error"]["data"].is_null());

    // shutdown
    assert_eq!(responses[7]["id"], 7);
    assert_eq!(responses[7]["result"], serde_json::json!({"ok": true}));
}

#[test]
fn blank_lines_are_ignored_and_eof_exits() {
    let bin = env!("CARGO_BIN_EXE_contract-extract");
    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn contract-extract");
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, "").unwrap();
        writeln!(stdin, "{}", r#"{"jsonrpc":"2.0","id":1,"method":"describe"}"#).unwrap();
        writeln!(stdin, "   ").unwrap();
    }
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1);
    let response: serde_json::Value = serde_json::from_str(stdout.lines().next().unwrap()).unwrap();
    assert_eq!(response["result"]["id"], "contract-extract");
}
