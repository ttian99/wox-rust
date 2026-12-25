# 更新日志

## [v1.1.0](https://github.com/ttian99/wox-rust/releases/tag/v1.1.0)

**Windows x64** · [下载 ZIP 免安装版](https://github.com/ttian99/wox-rust/releases/download/v1.1.0/WoxRust-1.1.0-windows-x64.zip) · [下载 MSI 安装版](https://github.com/ttian99/wox-rust/releases/download/v1.1.0/WoxRust-1.1.0-windows-x64.msi)

本次更新让搜索窗口更适合键盘操作，也可以把自己调好的外观分享给别人。首次启动后输入 `:sys`，按 **Alt + 2** 打开记事本，无需安装 Everything。

### 搜索与输入

- **Alt + 1～9** 对应当前可见的结果。滚动后编号跟随列表，鼠标悬停不会改变回车打开的项目。
- 标题与路径可分别调节字号。长路径优先保留文件名和末级目录。常规页可设置最多显示 1～20 行，并记住拖动位置。
- 改进中文输入法组合期间的焦点处理、快捷键冲突提示和系统唤醒后的重新注册。搜索来源异常时隔离失败请求，减少过期结果触发的重绘。

### 设置与隐私

- **Ctrl + F** 查找设置，回车聚焦，**F3** 切到下一项。小屏可滚动，关闭前提示未保存的修改。
- 外观页支持自定义背景、文字、强调色及圆角。可以导入和导出 `.theme.json`，导入后按 **Ctrl + S** 保存。
- 可检查目录、查看索引进度、筛选网页模板与快捷命令，并查看插件版本、运行结果和诊断信息。
- **清空历史** 会保留学习排序中的查询偏好。要一起清理查询偏好和使用次数，请在启动器按 **F7** 并确认。收藏和置顶仍保留。

![外观与主题](docs/images/appearance.png)

### 升级与验证

退出托盘中的旧实例，备份 `%LOCALAPPDATA%\WoxRust`。ZIP 请完整解压到新目录，MSI 安装到当前用户。文件混搜需运行 Everything 并保留随包的 `Everything64.dll`。程序和安装包未签名，可用 PowerShell 的 `Get-FileHash` 核对同名 `.sha256` 附件。

本地 5,000 轮唤起和程序搜索、500 次文件查询通过，期间仍有少量超过 100 毫秒的请求。已检查 MSI 升级规则和解包内容，尚未在隔离系统中实测覆盖安装与卸载，也未完成 8 小时连续驻留验证。

[使用指南](https://github.com/ttian99/wox-rust/blob/v1.1.0/docs/guide.md) · [完整变更](https://github.com/ttian99/wox-rust/compare/v1.0.1...v1.1.0)

## [v1.0.1](https://github.com/ttian99/wox-rust/releases/tag/v1.0.1)

新增 10 种 Wox 风格配色、九个设置分类、外观预览和搜索框右键菜单，支持拖放程序目录和调整剪贴板容量。

## [v1.0.0](https://github.com/ttian99/wox-rust/releases/tag/v1.0.0)

首个正式版，提供 Windows x64 程序启动、拼音匹配、Everything 文件搜索和快捷命令，支持 ZIP 与 MSI 两种分发方式。
