# Wox Rust 官方插件示例库

本目录与宿主同仓维护，沿用项目 [MIT 许可证](../../LICENSE)。从项目根目录运行以下 PowerShell 命令。

| 示例 | 源码 | 清单 | 构建命令 |
| --- | --- | --- | --- |
| Rust | [echo.rs](../echo.rs) | [echo.json](echo.json) | `./examples/plugins/build.ps1` |
| Python 3 | [echo.py](echo.py) | [pyecho.json](pyecho.json) | `./examples/plugins/build.ps1 -Python` |

Rust 使用宿主 Cargo.lock。Python 使用已安装 PyInstaller 的 Windows Python 环境，业务代码仅依赖标准库。两种示例都只处理输入并返回文本，不需要额外权限。

构建产物在 `target/plugin-examples/<名称>/`。选择其中的 ZIP 安装，或直接选择生成的 plugin.json。不要选择源码目录中的模板。启用并保存后输入 `:plug echo 你好` 或 `:plug pyecho 你好`。按回车运行，再按回车复制结果。

在实际运行的 plugin.json 旁创建 config.json，写入 `{"prefix":"来自插件 " }`。再次运行应得到“来自插件 你好”。如需修改示例再安装，请先更新对应模板的版本号。

开发新插件时复制模板，更换 id、entry 和权限声明，同步更新构建脚本中的输出名称。详见[协议与排错](../../docs/plugins.md)。
