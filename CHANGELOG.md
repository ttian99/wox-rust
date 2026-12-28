# 更新日志

## [v1.8.0](https://github.com/ttian99/wox-rust/releases/tag/v1.8.0)

- 新增图片及文件列表历史，默认关闭且仅保存在内存中。支持按类型和收藏组筛选、顺序粘贴、转换格式、暂停采集及分类清理。
- 新增加密多行片段和代码模式。支持动态日期、时间、剪贴板文本及非私密片段导入导出。
- 新增 `:flow` 步骤编排和 `@名称 参数` 入口。支持启动程序、打开目录或网页、复制文本、条件等待、延时和单次授权脚本。
- 工作流导入时清除热键并保持禁用，参数按行编辑。预览时锁定脚本，启动前复核文件标识和参数。取消或超时后停止后续步骤。
- 优化重复图片内存占用。私密输出标注 Windows 排除监控标记，第三方应用仍可能读取系统剪贴板。
- 第三方输入法内存占用和偶发文件首查超时继续跟踪。24 小时驻留待验收。

## [v1.7.0](https://github.com/ttian99/wox-rust/releases/tag/v1.7.0)

- 新安装默认极简首页。旧配置保留常用与收藏，支持自定义收藏首页。新增命令和网址收藏，回填后需再次确认。
- Ctrl+G 切换分组，Tab 切换类别，Ctrl+F 在当前结果中搜索。Ctrl+K 打开操作面板，Alt+上下键复用历史，F4 切换单行模式。
- F3 预览本地图片、文本、源码和目录。Shift+PgUp/PgDn 翻阅文字。Insert 或 Ctrl+单击多选后可复制文件、路径和名称。
- Ctrl+L 可视化筛选，Ctrl+S 保存文件搜索，输入 :saved 查找。cd 支持 Tab 补全。Everything 离线时支持指定目录内的有限搜索。
- 文件查询复用 SDK 模块，等待时响应新请求。增加解码边界和预览缓存释放测试，改善高对比度、窄窗和缩放下的可读性。
- 继续跟踪首次查询偶发超时及部分第三方输入组件加载后的内存占用。

## [v1.6.0](https://github.com/ttian99/wox-rust/releases/tag/v1.6.0)

- 增加多音字、拼音模糊匹配、单次输入纠错和中文片段逆序匹配。新增程序与目录筛选入口，支持路径别名前缀查找。
- 搜索来源页可编辑同义词并按界面语言显示匹配原因。排序考虑距上次使用的天数，兼容旧版数据。
- 加强配置原子保存和异常恢复，提供安全模式、禁用插件、本地诊断和重置主题参数。
- 降低空闲索引复查频率，合并重复刷新请求。查询超时后丢弃旧回复，文件搜索按需保留 SDK 引用。
- 已知问题：部分第三方输入组件加载后进程私有内存仍可能高于 20 MB。

## [v1.5.1](https://github.com/ttian99/wox-rust/releases/tag/v1.5.1)

- 搜索时直接遍历缓存候选或完整索引，保留原有前缀匹配规则。
- 修复新版 Cargo 输出路径变化导致 Echo 测试找不到示例程序的问题。
- 固定 Rust 工具链，增加主分支与标签构建检查、安装包内容校验和发布附件核对。
- v1.5.0 用户可从设置中的“关于与配置”检查更新。更早版本请退出程序、备份数据后手动升级。

## [v1.5.0](https://github.com/ttian99/wox-rust/releases/tag/v1.5.0)

- 在“设置 → 关于与配置”手动检查更新，或自行开启启动检查。下载后校验包名、SHA-256 和发布签名，安装前仍需确认。
- ZIP 更新会先备份程序文件。替换失败、启动失败或新进程在 3 秒内以非零状态退出时，尝试恢复旧版。MSI 使用 Windows Installer 的安装事务。
- 中文输入组合期间延后判断焦点切换，减少候选窗弹出时误隐藏。重复唤起时跳过不必要的窗口移动和缩放。
- 文件查询等待超过 1.2 秒时结束本次界面等待，丢弃迟到的结果，避免覆盖后续搜索。

v1.4.0 及更早版本须手动升级。升级前请退出托盘程序并备份个人数据。详见[更新与恢复](docs/guide.md#updates)。

## [v1.4.0](https://github.com/ttian99/wox-rust/releases/tag/v1.4.0)

**Windows x64** · [ZIP 免安装版](https://github.com/ttian99/wox-rust/releases/download/v1.4.0/WoxRust-1.4.0-windows-x64.zip) · [MSI 安装版](https://github.com/ttian99/wox-rust/releases/download/v1.4.0/WoxRust-1.4.0-windows-x64.msi) · [完整变更](https://github.com/ttian99/wox-rust/compare/v1.3.0...v1.4.0)

**官方示例插件** · [Count 字数统计](https://github.com/ttian99/wox-rust/releases/download/v1.4.0/count-1.0.0.zip) · [Echo 文本回显](https://github.com/ttian99/wox-rust/releases/download/v1.4.0/echo-1.0.0.zip) · [PyEcho Python 示例](https://github.com/ttian99/wox-rust/releases/download/v1.4.0/pyecho-1.0.0.zip)

下载插件 ZIP 后，在设置 → 插件 → 文件 / ZIP 中选择文件，核实来源后启用并保存。

- 新增插件清单和本地 ZIP 安装。支持独立配置编辑、可选升级迁移和单版本卸载。
- 启用前展示权限和 EXE 指纹，运行前校验文件变化。已有插件请先保存设置并重新确认来源。插件拥有当前用户权限，无沙箱。
- 设置页可查看运行日志。提供 Rust、Python 示例及本地字数统计插件。

## [v1.3.0](https://github.com/ttian99/wox-rust/releases/tag/v1.3.0)

**Windows x64** · [ZIP 免安装版](https://github.com/ttian99/wox-rust/releases/download/v1.3.0/WoxRust-1.3.0-windows-x64.zip) · [MSI 安装版](https://github.com/ttian99/wox-rust/releases/download/v1.3.0/WoxRust-1.3.0-windows-x64.msi) · [完整变更](https://github.com/ttian99/wox-rust/compare/v1.2.0...v1.3.0)

- 剪贴板历史支持置顶、预览、过期清理、来源排除和可选的 Ctrl+Alt+V。默认关闭，按需开启 Windows 当前账户加密保存。
- Ctrl+Enter 可向标准 EDIT 控件直接插入纯文本。切换窗口时校验目标进程，避免向错误窗口发送输入。
- 新增科学计算、单位与进制转换、日期时间、颜色、文本处理和窗口切换。输入 `:` 可按分组查找命令。
- 合并密集复制产生的加密写入，回退到配置备份时关闭剪贴板监听。修复非法日期、进制和非有限计算结果的校验。

## [v1.2.0](https://github.com/ttian99/wox-rust/releases/tag/v1.2.0)

**Windows x64** · [ZIP 免安装版](https://github.com/ttian99/wox-rust/releases/download/v1.2.0/WoxRust-1.2.0-windows-x64.zip) · [MSI 安装版](https://github.com/ttian99/wox-rust/releases/download/v1.2.0/WoxRust-1.2.0-windows-x64.msi) · [完整变更](https://github.com/ttian99/wox-rust/compare/v1.1.0...v1.2.0)

- 程序搜索支持汉字拼音混输、多词匹配及英文拼写容错。可按关键词置顶、隐藏与恢复结果，按启动频次、最近使用顺序和本地选择调整排序。
- 同一程序的普通快捷方式和文件结果合并。带参数或指定工作目录的快捷方式单独保留。
- 文件搜索新增 `:es` 原生查询和 `:file` 示例列表。支持目录范围、类型、大小、创建与修改时间过滤，以及名称、路径、大小和修改时间排序。
- 文件可拖出复制或通过菜单复制到剪贴板。新增带引号路径、主目录导航和更明确的 SDK 缺失与超时提示。
- 升级前退出旧版并备份 `%LOCALAPPDATA%\WoxRust`。配置格式沿用版本 1，首次启动自动增加隐藏结果表。安装包未签名。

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
