# Wox Rust

**[下载 v1.7.0](https://github.com/ttian99/wox-rust/releases/tag/v1.7.0)** · Windows x64 · 解压后约 3.12 MiB · [更新日志](CHANGELOG.md) · [MIT](LICENSE)

Windows x64 上的轻量启动器，使用 Rust 和原生 Win32 界面实现。按 **Ctrl + Alt + Space** 唤起搜索框，输入程序名、拼音或文件名，回车打开。输入中文冒号 `：` 或英文冒号 `:` 可以浏览全部快捷入口。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/commands-dark.png">
  <img src="docs/images/commands-light.png" alt="Wox Rust 快捷入口，显示目录导航、收藏、常用程序和剪贴板等命令" width="800">
</picture>

[使用指南](docs/guide.md) · [插件开发](docs/plugins.md) · [构建与发布](docs/release.md) · [第三轮开发计划](docs/p20-p29.md) · [第二轮计划与实测](docs/p10-p19.md)

## v1.8.0 候选版 · 剪贴板、片段与工作流

公开下载仍为 v1.7.0。以下功能可在本地候选版体验。

- 在“设置 → 隐私与历史”开启剪贴板记录。图片和文件列表分别开启，限本次运行。输入 `:clip`，按 **Insert** 标记多条文本，**Ctrl + Enter** 按选择顺序粘贴。
- 用 `:snip` 保存多行模板或代码，支持 `{{date}}`、`{{time}}` 和 `{{clipboard}}`。私密片段默认不导出。
- 在 `:flow` 导入[示例工作流](examples/workflows.json)，检查步骤后启用“日报”。输入 `@日报 完成项目验收`，检查预览并确认，生成的文本会替换系统剪贴板。
- 用表单编辑步骤，程序参数每行一个。工作流使用明文 JSON，仅导入可信配置。脚本每次运行需另行授权。详见[使用与安全说明](docs/guide.md#clipboard)。

![剪贴板收藏分组与有序多选](docs/images/clip-groups.png)

![开发工作流步骤列表](docs/images/workflow-steps.png)

## v1.7.0 · 首页与文件预览

本版新增三种首页、结果分组和文件预览，详见[使用指南](docs/guide.md)。

- 输入 `:file type:code`，选择本地源码文件后按 **F3**。按 **Shift + PgUp / PgDn** 翻阅右栏内容。
- 用 **Insert** 或 **Ctrl + 单击** 勾选文件，再按 **Ctrl + K** 批量复制文件、路径或名称。
- 按 **Ctrl + L** 调整筛选条件，**Ctrl + S** 保存或取消保存，输入 `:saved` 找回搜索。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/preview-dark.png">
  <img src="docs/images/preview-light.png" alt="文件多选与 Rust 源码预览" width="800">
</picture>

![文件筛选与保存搜索](docs/images/file-filters.png)

## 下载与升级

| 下载 v1.7.0 | 启动方法 | 校验文件 |
| --- | --- | --- |
| [ZIP 免安装版](https://github.com/ttian99/wox-rust/releases/download/v1.7.0/WoxRust-1.7.0-windows-x64.zip) | 完整解压到固定目录，运行 `wox-rust.exe`。 | [ZIP SHA-256](https://github.com/ttian99/wox-rust/releases/download/v1.7.0/WoxRust-1.7.0-windows-x64.zip.sha256) |
| [MSI 安装版](https://github.com/ttian99/wox-rust/releases/download/v1.7.0/WoxRust-1.7.0-windows-x64.msi) | 安装到当前用户目录，从开始菜单打开 **Wox Rust**。 | [MSI SHA-256](https://github.com/ttian99/wox-rust/releases/download/v1.7.0/WoxRust-1.7.0-windows-x64.msi.sha256) |

v1.5.x 用户可从“设置 → 关于与配置 → 检查更新”升级。

**升级前**请退出托盘中的旧实例，并备份 `%LOCALAPPDATA%\WoxRust`。两个版本共用这份数据。ZIP 用户建议解压到新目录，避免残留文件。GitHub 的 **Source code** 压缩包需自行编译。

ZIP 和 MSI 附有独立更新签名（.sig），程序及安装包没有 Windows Authenticode 签名。可在下载目录执行以下命令，将结果与对应的校验文件比较。

```powershell
Get-FileHash .\WoxRust-1.7.0-windows-x64.zip -Algorithm SHA256
```

首次启动默认显示搜索框，支持拖动空白搜索栏和右键编辑。按 **Ctrl + Alt + Space** 唤起，右键点击搜索框，选择 **设置**。需要拼音搜索时按 **F2** 开启。文件混搜需要另行运行 [Everything](https://www.voidtools.com/) 并将 x64 SDK 的 `Everything64.dll` 放在程序旁边。程序搜索、计算和目录导航可以独立使用。

## 应用内更新

从 v1.4.0 或更早版本升级时，请先退出托盘程序，备份 `%LOCALAPPDATA%\WoxRust`，再手动安装新版。

![关于与配置中的检查更新按钮和启动检查开关](docs/images/updates.png)


v1.7.0 在“设置 → 关于与配置”中提供手动检查和可选的启动检查。默认不会自动联网。更新包通过 SHA-256 与独立发布签名检查后仍需确认安装。[查看更新与恢复说明](docs/guide.md#updates)。

## 插件管理

官方示例插件下载 · [Count 字数统计](https://github.com/ttian99/wox-rust/releases/download/v1.7.0/count-1.0.0.zip) · [Echo 文本回显](https://github.com/ttian99/wox-rust/releases/download/v1.7.0/echo-1.0.0.zip) · [PyEcho Python 示例](https://github.com/ttian99/wox-rust/releases/download/v1.7.0/pyecho-1.0.0.zip)

下载插件 ZIP 后，从设置 → 插件 → 文件 / ZIP 安装可信的[本地示例](examples/plugins/README.md)。启用并保存后，输入 `:plug count 你好 🦀` 统计字符和字节。已有插件需重新保存设置并确认来源。

![插件管理](docs/images/plugins.png)

## v1.3.0 新功能

本版新增剪贴板增强和效率工具。输入 `:` 浏览分组，试试 `: 转换` 筛选命令，或用 `:clip` 搜索已开启的剪贴板历史。

![按分组筛选转换命令](docs/images/tool-filter.png)

## 智能搜索

在「设置 → 搜索来源」增加可编辑的程序同义词、模糊拼音和匹配原因。输入 `:app 浏览器` 只查程序，`:folder 项目` 只查目录。F2 开启拼音后可以试试 `微xin`、`weixni`。历史加权随时间衰减，置顶不受影响。

![搜索来源与自定义同义词](docs/images/search-sources.png)

在同义词编辑框中每行填写一组，例如 `开发 = Visual Studio Code | Rider`。保存后立即重建程序匹配词，重复词会提示行号。实际结果取决于本机程序名称。

## 智能搜索与文件操作

**找程序**　按 F2 开启拼音后试试 `微xin`、`wei信`。英文名称支持轻量拼写纠错，例如 `chorme`。右键可以按关键词置顶或隐藏结果，输入 `:hidden` 恢复。关闭记录后暂停个性化排序。

**找文件**　开启 Everything 后输入 `:file`，用方向键选择示例，按回车填入，再继续输入文件名。输入 `:es` 加空格可直接使用 Everything 语法。

![文件搜索示例，可选择按时间、类型、目录和大小筛选](docs/images/file-help.png)

| 想找什么 | 输入示例 |
| --- | --- |
| 工作目录及子目录中最近修改的文档 | `:file in:"D:\My Files" type:doc sort:-time` |
| 只查当前目录中的源文件 | `:file parent:D:\Work ext:rs;toml` |
| 先看最大的视频文件 | `:file type:video min:1gb sort:-size` |
| 名称包含“项目”的目录 | `:es folder: 项目` |

文件结果可拖出复制，右键可复制文件、名称或路径。按 **Ctrl + Shift + E** 在资源管理器中选中目标，按 **Ctrl + →** 在启动器中浏览所在目录。

## 试一试

输入 `:sys`，按 **Alt + 2** 打开记事本。滚动后，数字快捷键跟随当前可见行。鼠标悬停只改变底色，按回车仍会打开键盘选中项。

![输入 :sys 查找 Windows 系统工具](docs/images/launcher.png)


| 在搜索框输入 | 可以做什么 |
| --- | --- |
| `vs code` | 用首字母和单词查找 Visual Studio Code。 |
| `:file 报告 type:pdf modified:today` | 查找今天修改的 PDF 报告，需要 Everything。 |
| `:win` 或 `:set 蓝牙` | 切换已打开的窗口，或进入 Windows 蓝牙设置。 |
| `:bm github` | 搜索 Chrome 和 Edge 的本地书签。 |
| `:calc sqrt(9)+2^3` | 计算得到 11，回车复制结果。 |
| `:unit 32 F C` | 将华氏温度换算为摄氏温度。 |
| `:text b64 你好：世界` | 对中文文本进行 Base64 编码。 |
| `?` | 查看可用的网页搜索关键词。 |

选中结果后按 **Ctrl + O** 查看可用操作。常用程序可按 **Ctrl + D** 收藏，输入 `b` 查看收藏。更多示例见[命令、快捷键和常见问题](docs/guide.md)。

## 效率工具（v1.3.0）

输入 `:` 查看命令。用 `:base 0xff` 同时查看四种进制，用 `:time` 获取当前时间戳，或用 `:win chrome` 按进程名切换窗口。输入 `:color #2374cf` 预览颜色，选中所需格式按回车复制。

![颜色预览及 HEX、RGB、HSL 转换](docs/images/color-tools.png)

更多例子见[效率工具使用指南](docs/guide.md#productivity)。

## 外观与设置

右键搜索框选择 **设置**，按 **Ctrl + F** 查找选项。外观页提供跟随系统、浅色、深色及 10 种 Wox 风格配色，支持预览和滑块调节。

- **常规** 可设置显示 1～20 行，选择“记住拖动位置”后，重启也会恢复窗口的相对位置。
- **外观** 可分别调整标题与路径字号、圆角和透明度。试试自定义颜色 `#142036 #FFFFFF #7CCBFF`，也可以将配色和窗口参数导出成 `.theme.json` 分享。
- **设置搜索** 输入关键词后按回车定位，按 **F3** 查找下一项，按 **Ctrl + S** 保存。

![外观设置与配色预览](docs/images/appearance.png)

## 从源码运行

在 Windows x64 上准备 Rust MSVC 工具链、Visual Studio C++ 构建工具和 Windows SDK。项目声明的最低 Rust 版本为 1.86。首次构建需要下载 Cargo 依赖。在仓库根目录用 PowerShell 执行：

```powershell
cargo build --release --locked
.\target\release\wox-rust.exe
```

如需文件搜索，将 [Everything SDK](https://www.voidtools.com/support/everything/sdk/) 中的 `Everything64.dll` 复制到 `target\release\`，再启动程序。仅构建启动器无需准备打包用的 SDK 源文件。

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

常规测试默认跳过依赖真实桌面、外部程序或专用测试目录的用例。完整验证步骤和 ZIP、MSI 生成方式见[发布指南](docs/release.md)。

## 数据与权限

- 配置和历史位于 `%LOCALAPPDATA%\WoxRust`。**F6** 暂停或恢复记录，**F7** 确认后清空历史、使用次数及查询偏好。
- 剪贴板历史默认关闭，开启后默认只在内存中保留 30 条文本。v1.3.0 可在“隐私与历史”中单独启用加密保存、过期清理、来源排除及 Ctrl+Alt+V。详见[剪贴板使用说明](docs/guide.md#clipboard)。
- CMD 和外部插件会执行本机代码。插件默认未配置，没有沙箱，仅启用可信插件。v1.7.0 可安装本地 ZIP，支持配置编辑、升级迁移、运行日志和启动前 SHA-256 校验。详见[插件协议和示例](docs/plugins.md)。

<details>
<summary>查看隐私与历史设置</summary>

“清空历史”仅移除查询和启动记录，查询词仍可能保存在学习排序中。可单独清除学习排序，或按 **F7** 一起清理。收藏和置顶将保留。

![历史、学习排序和剪贴板的独立清理入口](docs/images/clipboard-settings.png)

</details>

## 代码入口

| 目录或文件 | 职责 |
| --- | --- |
| [src/ui.rs](src/ui.rs) · [src/panel.rs](src/panel.rs) | 窗口、输入法、结果绘制和键鼠操作 |
| [src/search.rs](src/search.rs) · [src/worker.rs](src/worker.rs) | 程序匹配、后台索引、文件查询和图标缓存 |
| [src/settings.rs](src/settings.rs) · [src/settings_view.rs](src/settings_view.rs) | 设置交互、布局和主题预览 |
| [src/config.rs](src/config.rs) · [src/records.rs](src/records.rs) | 配置读写、历史、收藏和排序偏好 |
| [examples/echo.rs](examples/echo.rs) | 可独立编译的示例插件 |
| [scripts](scripts/) | 构建、打包、性能测量和桌面回归 |

## 许可证

Wox Rust 采用 [MIT 许可证](LICENSE)。Copyright © 2026 ttian99。

第三方依赖和随包组件遵循各自的许可条款，详见发布包中的 `THIRD-PARTY.txt` 和 [pinyin 许可文件](vendor/pinyin-0.10.0/LICENSE)。
