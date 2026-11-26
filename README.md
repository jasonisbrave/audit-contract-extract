# 借款合同关键信息提取

独立功能项目，插件 id：`contract-extract`。

- 插件契约：`plugin.json`（JSON-RPC stdio，`api_version=1`）
- 技能说明：`SKILL.md`
- 业务实现：`src/contract_plugin/`
- 测试：`tests/`

## 单独运行

```powershell
python -m pytest
python -m contract_plugin
```

## 接入工具箱

工具箱通过 `plugins/contract-extract` 目录联接或签名插件包加载；本仓库不依赖工具箱源码。
