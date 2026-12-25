# Wox Rust 外部插件 v1

在仓库根目录运行 `cargo build --locked --example echo`。右键搜索框，打开设置 → 插件，名称填 `echo`，选择仓库下的 `target/debug/examples/echo.exe`，勾选启用，点击添加或更新并保存。输入 `:plug echo 你好：世界`，回车运行，再回车复制返回文本。调试版示例保留 `__timeout` 和 `__large` 两个异常测试输入。示例不随发布包分发。

插件默认关闭。仅使用可信路径下的可信 EXE。它以当前用户权限运行，可访问文件和网络。Windows 作业对象帮助清理进程，不提供安全沙箱。更改查询会丢弃旧结果，已经开始的外部操作可能继续执行。插件配置留在本机，导出设置时移除。

每次调用创建一个进程，不经命令行解释器。标准输入为一份 UTF-8 JSON，读到 EOF 为止。

```json
{"version":1,"query":"你好：世界"}
```

标准输出只写一份 UTF-8 JSON 并以退出码 0 结束。标准错误丢弃。最多 65536 字节，1 至 30 项，标题非空且不含控制字符，复制文本不能含 NUL。额外字段会导致解析失败。结果仅能复制文本。插件串行执行，等待上限 3 秒。

```json
{"items":[{"title":"Echo","text":"你好：世界"}]}
```

## P17 插件包（v1.4.0 开发中）

v1.3.0 及以前请沿用上面的 EXE 方式。完整样例和打包脚本见[官方示例库](../examples/plugins/README.md)。

### 安装与升级

1. 在设置 → 插件 → 文件 / ZIP 选择本地 ZIP。宿主调用系统自带 Windows PowerShell 在后台解包，最长等待约 10 秒。企业策略禁用 PowerShell 时，可手动解包、检查内容后选择 plugin.json。
2. ZIP 根目录只放 plugin.json 和一个 EXE，不要外层目录。压缩包和解压后的 EXE 分别最多 32 MiB。安装目录为 %LOCALAPPDATA%\\WoxRust\\plugins\\插件ID-版本，不会覆盖同版本。升级时使用新版本号，手动迁移配置。
3. 安装后先检查名称、路径及权限。勾选启用，添加或更新并保存，核对风险提示。相同名称会选中原记录。取消保存不会删除已解包的目录。
4. 运行 `:plug echo 测试`。取消勾选并保存可停用。删除列表项后保存可解除注册，确认不再使用后自行移除对应目录。
5. 保存设置会停止旧任务。每次回车启动一个新进程，重新读取清单和配置，无需重启宿主。宿主不会撤回已完成的文件写入等操作。

### 清单

```json
{
  "protocol": 1,
  "id": "echo",
  "version": "1.0.0",
  "entry": "echo.exe",
  "permissions": [],
  "timeout_ms": 3000
}
```

使用 UTF-8 无 BOM，清单最多 16 KiB。除 timeout_ms 外字段必填，拒绝未知字段。

| 字段 | 约束 |
| --- | --- |
| protocol | 整数 1，区别于插件发布版本 |
| id | 1–64 个 ASCII 小写字母、数字、下划线或连字符 |
| version | 三段十进制非负整数，每段不超过 4294967295，不使用多余前导零 |
| entry | 同目录文件，主文件名沿用 id 字符规则并允许大写，后缀固定为 .exe |
| permissions | 最多五项，可声明 files 文件、network 网络、clipboard 剪贴板、process 子进程、system 系统操作 |
| timeout_ms | 100–3000 毫秒，默认 3000 |

**权限只用于告知风险。** 即使权限数组为空，程序仍可使用当前用户的权限。宿主不验证作者或数字签名，原路径文件变化不会再次请求确认。请勿从不可信或他人可写的目录运行插件。

### 配置与调试

在 plugin.json 旁新建 config.json，内容例如 `{"prefix":"收到 " }`。文件为不超过 16 KiB 的 UTF-8 JSON 对象，缺省为空对象。配置明文保存在本机，不要放入密码或令牌。仅清单插件收到额外的 config 字段。工作目录为清单所在目录，完整请求最多 64 KiB。

```json
{"version":1,"query":"测试","config":{"prefix":"收到 "}}
```

在插件设置页查看上次状态。%LOCALAPPDATA%\\WoxRust\\plugins.log 按行记录 Unix 秒、路径散列、耗时和状态，达到 128 KiB 后轮换为 plugins.old.log。日志省略查询、配置、标准输出和错误流。超时请检查是否读取 stdin 到 EOF。无效 JSON 请检查 stdout 是否混入调试信息。配置错误请核对编码、大小及顶层对象。

在仓库根目录构建示例后运行 `cargo test --locked plugins:: -- --include-ignored --test-threads=1`，覆盖清单、配置、进程退出、超时和 ZIP 安装。
