fn main() {
    // ONNX 推理/解析在部分构建配置下栈占用较大；在独立的大栈线程中运行服务。
    let worker = std::thread::Builder::new()
        .name("contract-extract".to_string())
        .stack_size(32 * 1024 * 1024)
        .spawn(contract_extract::rpc::serve);
    let handle = match worker {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("contract-extract: 启动工作线程失败：{error}");
            std::process::exit(1);
        }
    };
    match handle.join() {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            eprintln!("contract-extract: {error}");
            std::process::exit(1);
        }
        Err(_) => {
            eprintln!("contract-extract: 工作线程异常退出");
            std::process::exit(1);
        }
    }
}
