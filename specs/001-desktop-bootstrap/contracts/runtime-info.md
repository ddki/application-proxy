# 桌面命令 runtime_info

调用方为 `src/lib/runtime.ts`，实现位于 `src-tauri/src/commands.rs`。命令只读，不接收参数，不涉及网络与磁盘访问。

成功时返回如下结构。

```json
{
  "version": "0.1.0",
  "platform": "Windows",
  "arch": "x86_64"
}
```

- `version` 来自桌面程序的 Cargo 包版本。
- `platform` 是 Rust 编译目标的系统名称，未知系统保留原标识。
- `arch` 是 Rust 编译目标架构，可能与运行设备的物理架构不同。

命令调用失败时前端进入可重试状态。普通浏览器跳过调用，显示预览状态。新增字段或修改类型时同步更新 TypeScript 定义及弹窗。
