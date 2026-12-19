use thiserror::Error;

/// 插件错误：业务错误映射为 JSON-RPC code 2，其余映射为 -32603。
#[derive(Debug, Error)]
pub enum PluginError {
    #[error("{0}")]
    Business(String),
    #[error("{0}")]
    Internal(String),
}

impl PluginError {
    pub fn business(message: impl Into<String>) -> Self {
        Self::Business(message.into())
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }

    pub fn rpc_code(&self) -> i64 {
        match self {
            Self::Business(_) => 2,
            Self::Internal(_) => -32603,
        }
    }
}

pub type Result<T> = std::result::Result<T, PluginError>;
