# Wox Rust

Windows x64 上的轻量启动器，使用 Rust 和原生 Win32 界面实现。按 **Ctrl + Alt + Space** 唤起搜索框，输入程序名、拼音或文件名，回车打开。输入中文冒号 `：` 或英文冒号 `:` 可以浏览全部快捷入口。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/commands-dark.png">
  <img src="docs/images/commands-light.png" alt="Wox Rust 快捷入口，显示目录导航、收藏、常用程序和剪贴板等命令" width="800">
</picture>

[使用指南](docs/guide.md) · [插件开发](docs/plugins.md) · [构建与发布](docs/release.md) · [开发记录](docs/wox-rust-development-plan.md)

## 开始使用

| 手头的文件 | 启动方法 |
| --- | --- |
| `WoxRust-1.0.1-windows-x64.zip` | 将全部文件解压到固定目录，双击 `wox-rust.exe`。 |
| `WoxRust-1.0.1-windows-x64.msi` | 安装到当前用户目录，从开始菜单启动 **Wox Rust**。 |
| Git 仓库或 GitHub 的 **Download ZIP** | 这是源代码，按下方步骤编译。 |

[下载 v1.0.1](https://github.com/ttian99/wox-rust/releases/tag/v1.0.1)。安装包和程序尚未签名。两种安装方式共用本机用户数据，切换前请先退出托盘中的旧实例。

首次启动默认显示搜索框，支持拖动空白搜索栏和右键编辑。按 **Ctrl + Alt + Space** 唤起，右键点击搜索框，选择 **设置**。需要拼音搜索时按 **F2** 开启。文件混搜需要另行运行 [Everything](https://www.voidtools.com/) 并将 x64 SDK 的 `Everything64.dll` 放在程序旁边。程序搜索、计算和目录导航可以独立使用。

## 试一试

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

## 外观与设置

右键搜索框选择 **设置**，按 **Ctrl + F** 查找选项。外观页提供跟随系统、浅色、深色及 10 种 Wox 风格配色，支持预览和滑块调节。

![v1.0.1 外观设置及主题预览](docs/images/appearance.png)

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
- 剪贴板历史默认关闭。开启后默认保留 30 条文本，可设置为 1–100 条，仅存于内存。退出程序后收藏的剪贴板内容也会清空。
- CMD 和外部插件会执行本机代码。插件默认未配置，没有沙箱，仅启用可信 EXE。详见[插件协议和示例](docs/plugins.md)。

## 代码入口

| 目录或文件 | 职责 |
| --- | --- |
| [src/ui.rs](src/ui.rs) · [src/panel.rs](src/panel.rs) | 窗口、输入法、结果绘制和键鼠操作 |
| [src/search.rs](src/search.rs) · [src/worker.rs](src/worker.rs) | 程序匹配、后台索引、文件查询和图标缓存 |
| [src/config.rs](src/config.rs) · [src/records.rs](src/records.rs) | 配置读写、历史、收藏和排序偏好 |
| [examples/echo.rs](examples/echo.rs) | 可独立编译的示例插件 |
| [scripts](scripts/) | 构建、打包、性能测量和桌面回归 |

## 许可证

Wox Rust 采用 [MIT 许可证](LICENSE)。Copyright © 2026 ttian99。

第三方依赖和随包组件遵循各自的许可条款，详见发布包中的 `THIRD-PARTY.txt` 和 [pinyin 许可文件](vendor/pinyin-0.10.0/LICENSE)。
