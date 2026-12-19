use std::path::PathBuf;

/// 测试用合成合同样例（借款合同，字段均为虚构）。
pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}
