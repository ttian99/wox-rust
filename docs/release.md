# Wox Rust 1.8.0 发布与验收

[项目首页](../README.md) · [使用指南](guide.md) · [随包速查](README.txt) · [插件协议](plugins.md) · [进度和实测数据](p10-p19.md)

## 选择安装方式

| 项目 | 免安装 ZIP | 当前用户 MSI |
|---|---|---|
| 启动方式 | 解压后双击 wox-rust.exe | 从开始菜单启动 Wox Rust |
| 程序位置 | 用户选择的目录 | %LOCALAPPDATA%\Programs\WoxRust |
| 移除 | 退出托盘后移除解压目录 | 退出托盘后从 Windows 已安装的应用卸载 |

两种方式共用 %LOCALAPPDATA%\WoxRust，包含设置、历史数据库、索引和日志。ZIP 仅免安装，不隔离个人数据。关闭旧版后备份整个数据目录。若移动程序，先在旧版关闭开机启动，再在新版启用。MSI 不主动修改用户偏好，不删除个人数据。回退前应退出程序、卸载安装版并恢复备份。配置文件格式与数据库版本继续使用 1，旧版的可选字段由默认值补齐。遇到较新的数据库版本会暂停记录，避免修改原库。

v1.4.0 尚无应用内更新。v1.5.0 起启用独立更新签名，Windows 程序本身仍无 Authenticode 签名。分发时提供同一次构建的 SHA-256 文件。校验时将 Get-FileHash 输出与可信渠道保存的摘要核对。重新打包可能改变时间戳或 MSI 包代码。

## v1.5.1 起的发布顺序

1. 本地和 Windows CI 使用 `rust-toolchain.toml` 指定的 Rust 1.91.1。升级工具链时同步验证 rustfmt、Clippy、常规测试、插件、签名与回滚。先更新版本、MSI ProductCode、跨版本基线及文档，推送 main。
2. 在干净的发布提交上运行 `./scripts/check-release-ci.ps1 -Commit (git rev-parse HEAD) -Tag v1.8.0`，成功后才创建并推送同提交的带注释标签。标签工作流会复核 main 的结果。失败时停止发布，保留已公开的标签。
3. 使用本地签名时，以 `-IncludeTag` 再次检查两次构建。下载对应标签运行的 windows-x64 制品，核对 GitHub 制品摘要及 commit.txt。将 ZIP、MSI、两个摘要、CSV 和 commit.txt 放入 target/package。ZIP 解压到同名无扩展名目录。检查版本和文件清单，完成 MSI 管理解包、签名、跨版本与窗口验收。禁止签名后再打包。
4. 在 GitHub 建立草稿，上传六个主包附件和三个经核对的示例 ZIP。通过进程环境变量 GH_TOKEN 提供有权读取草稿的凭据，用独立进程运行 `pwsh -NoProfile -File scripts/verify-release-assets.ps1 -ReleaseId <草稿数字编号>`。仅在验证通过后公开。公开后无需令牌再次检查，并用更新器实测 latest 和两种包的下载验签。

## 构建环境

在 Windows x64 交互桌面上使用 PowerShell 7、Rust MSVC 工具链、微软 C++ 构建工具、makecab 和 Windows Installer。离线构建需要已缓存的 Cargo.lock 依赖及 Rust 许可文件。从 [Everything SDK](https://www.voidtools.com/support/everything/sdk/) 准备 `target/sdk/dll/Everything64.dll` 和 `target/sdk/src/Everything.c`。脚本会校验 SDK DLL 和第三方许可。完整测试需要运行 Everything 并允许索引测试目录，退出已有 Wox Rust，释放默认热键。

## 首次准备依赖

在仓库根目录运行以下命令。联网获取依赖后，后面的发布脚本会使用本地缓存和仓库锁文件。

```powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
Get-FileHash .\target\sdk\dll\Everything64.dll -Algorithm SHA256
```

核对 DLL 的摘要与 [release.ps1](../scripts/release.ps1) 中固定的版本一致。只想运行启动器时可跳过 SDK 布置和打包步骤，参考[源码运行](../README.md#从源码运行)。

## 从仓库根目录执行

```powershell
cargo fmt --check
cargo clippy --target-dir target/lint --locked --offline --all-targets -- -D warnings
cargo test --locked --offline
cargo build --locked --offline --example echo
# 在交互桌面单独运行，需 Ctrl+Alt+V 可用。注册后注入热键消息，临时窗口会切换焦点，直接插入文本，不改系统剪贴板。
cargo test --locked --offline paste_window_pair -- --ignored --nocapture
# 需 Windows Python 及 PyInstaller，构建真实安装测试所需 ZIP
./examples/plugins/build.ps1 -Python
./examples/plugins/build.ps1 -Count
cargo test --locked --offline -- --ignored --skip live_release --skip stability --skip launch_fixtures --skip shell_drop_and_locate --skip sdk_recovery --skip paste_window_pair --test-threads=1
./scripts/verify-offline.ps1
./scripts/verify-transfer.ps1
./scripts/verify-launch.ps1
./scripts/release.ps1
./scripts/measure.ps1 -Label release -Cycles 5000 -Enforce
./scripts/verify-release.ps1
./scripts/verify-upgrade.ps1
pwsh -NoProfile -File scripts/verify-theme.ps1
```

每一步通过后再继续。verify-launch 会创建两个临时快捷方式，检查命令行参数和工作目录，并启动系统计算器。measure 使用隔离数据目录，每十轮进行一次文件查询。至少 3000 轮时还会比较预热后和末尾各 200 个样本的均值，私有内存增幅上限为 4 MiB，句柄、GDI 和 USER 对象各为 16。性能门槛见开发计划。

文件传输验证使用 target 下的独立目录，调用 Shell 复制临时文件并打开资源管理器核对选中项。不会改写剪贴板。

压力测试在屏幕外的窗口上测量显示、编辑框获焦和消息处理，不包含物理键盘到屏幕的整段延迟。若焦点断言失败，请记录轮次、窗口可见性、是否前台、是否聚焦父窗口及组合输入状态。桌面测试串行运行，避免切换前台应用。常规轮次保留当前输入环境。可单独执行 `./scripts/measure.ps1 -Label control -Cycles 1000 -NoIme` 进行对照，参数仅对测试线程调用 ImmDisableIME，不改变系统输入法或发布程序。此操作不能保证第三方扩展不加载。对照结果不替代常规轮次。

verify-theme 在独立测试实例中使用 Windows 目录及文件选择器。它导出含自定义配色、透明度和圆角的主题，恢复默认，重新导入，检查保存前后配置以及无关字段。测试数据位于 target 下随机目录。

release 脚本从 Cargo.toml 读取版本并校验 EXE 版本资源。target/package 下生成同名前缀的程序目录、ZIP、MSI、逐文件 CSV 和两个 SHA-256 文件。verify-release 校验 ZIP 和 MSI 管理解包结果，运行两轮完整桌面测试以及一轮无 SDK 降级测试。管理解包不注册安装，不验证实际开始菜单、卸载或修复。对外分发前建议在干净的 Windows 用户环境补做安装与卸载测试。

## 版本维护

正式版本使用三段数字。每次新版本在 scripts/installer.ps1 中生成新的 ProductCode，同一版本的重复构建保持该值，UpgradeCode 始终不变。修改 Cargo.toml 时同步更新 Cargo.lock、使用说明及 verify-window.ps1 单独运行时的默认路径。MSI 通过 Upgrade 表检测旧版，并在安装事务内移除。更新版本时为新包分配新的 ProductCode，保持 UpgradeCode 一致。安装前退出旧实例。确认测试通过后将源码和文档提交一次，并在对应提交创建带注释的本地版本标签。二进制发布物留在 target 目录。

## P18 更新包签名与草稿

更新器只接受 ttian99/wox-rust 的 latest 正式版本，限定三段数字、Windows x64、5,000,000 字节以内。更新包需要同名 .sha256 和 .sig 两个附件。签名消息为 ASCII 编码的“大写 SHA-256、两个空格、含版本及扩展名的文件名”，不含换行。使用 RSA-3072、PKCS#1 v1.5、SHA-256。不能更名或在签名后重新打包。

在 PowerShell 7 中构建并测试。下方版本号请使用准备发布的版本，先同步 Cargo、安装程序标识及文档。不要覆盖已发布版本。

```powershell
./scripts/release.ps1
$version = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
$base = "target/package/WoxRust-$version-windows-x64"
pwsh -NoProfile -File scripts/test-update.ps1
pwsh -NoProfile -File scripts/test-portable-update.ps1 -Base $base
cargo test --locked --offline live_release -- --ignored --nocapture
./scripts/sign-release.ps1 -Base $base
```

- 本机私钥位于 %LOCALAPPDATA%\\WoxRustSigning\\release.pk8.dpapi，由当前 Windows 用户保护。请妥善备份签名身份，单独复制密文到其他账户不能直接解密。不要提交、打印私钥或上传到发布附件。仅首次建立独立发行渠道才使用 -Initialize。公钥 src/update-key.txt 必须与已分发客户端保持一致。
- 主分支、PR 和手动触发执行 Windows 构建测试。本地签名发布时保持仓库变量 WOX_CI_DRAFT 未设置，以免标签推送后重复创建草稿。设置为 true 后推送与 Cargo 版本匹配的 v 标签会启动草稿任务。仓库需预先配置 WOX_SIGNING_PKCS8 Actions Secret，内容为匹配公钥的 PKCS#8 私钥的 Base64 编码。仅在受信任且受保护的标签上开放签名权限。密钥缺失或不匹配将停止草稿生成。也可以只在本机签名，手动上传上述六个主包附件与三个示例 ZIP。
- 草稿不会自动公开。发布前人工确认源码标签、版本、更新说明、签名和九项附件。GitHub latest 只应指向已验收的正式版。临时签名测试仅操作 target 下的隔离目录，不启动安装向导。

## P19 性能与驻留验收

包体按十进制字节计，release.ps1 检查 ZIP ≤3,000,000 字节和随包文件总和 ≤5,000,000 字节。生成安装包后，在项目根目录运行以下命令。长测需要机器保持唤醒，勿与其他使用 WoxRustVerify 的窗口验证并发执行。

```powershell
pwsh -NoProfile -File scripts/measure.ps1 -Label p19 -Cycles 5000 -Enforce
pwsh -NoProfile -File scripts/soak.ps1 -Seconds 300 -EnforceIdle
pwsh -NoProfile -File scripts/soak.ps1 -Seconds 86400 -EnforceIdle
```

- 桌面基准丢弃首轮预热。P95 采用向上取整的最近秩，唤起、程序、文件分别以 30、20、80 ms 为限。CSV 中 show_us、focus_us、paint_us 分别表示显示窗口、切换前台并聚焦输入框、处理消息并刷新窗口，三者之和为 wake_us。进程私有内存中位数上限 20,000,000 字节，包含进程内第三方组件。记录默认环境与对照数据，不从进程总量中扣除第三方内存。
- Cargo 缓存锁繁忙时，可对已编译且确认未变的测试文件使用 `-BuiltTest wox_rust-<16位哈希>.exe`。参数仅接受 release/deps 内的测试文件名，不会重新编译。修改源码后先通过 Cargo 构建再测。
- 驻留脚本运行独立配置的隐藏发布版，跳过 4 秒启动期。空闲 CPU 按进程累计 CPU 时间增量除以墙钟时间计算，100% 为占满一个逻辑核。将“接近零”量化为不超过 0.5% 单核，至少覆盖一次 180 秒索引周期。短测每秒采样，长测每分钟采样。样本不足或最大间隔超过两个周期加 2 秒则拒绝验收。监测私有内存中位数、首尾资源均值、意外退出和正常关闭。
- 短测只反映当前负载。连续 24 小时的合格记录才可用于 P19 长测验收。结果保存在脚本输出的隔离目录 soak.csv。

## 跨版本验收

保留可信的旧版 ZIP、MSI、摘要和 CSV 清单。新版完成签名后，在仓库根目录依次运行以下命令，每条使用独立进程。

```powershell
pwsh -NoProfile -File scripts/test-cross-version.ps1
pwsh -NoProfile -File scripts/verify-upgrade.ps1
pwsh -NoProfile -File scripts/verify-release.ps1
```

跨版本脚本将附件传输替换为本地读取，模拟旧进程已退出，用真实公钥验签两种包，只替换隔离目录中的 ZIP 版。重启使用窗口冒烟参数。此测试不覆盖线上附件、用户确认操作和真实 MSI 安装事务。发布前另在隔离 Windows 测试旧版安装、写入设置、升级、降级拦截、卸载及用户数据保留。

参见[签名密钥备份与恢复](signing.md)。

## 草稿恢复与隔离测试

上传中断后先保持原标签、提交和已签名制品。运行 `pwsh -NoProfile -File scripts/verify-release-assets.ps1 -ReleaseId <编号> -ResumeDraft`，使用环境变量 GH_TOKEN，仅补传草稿中缺失的附件。若存在额外、重复、上传不完整或摘要冲突的附件，先人工核查，脚本不会删除、覆盖或发布。完成后按原流程再次只读核验。

手动工作流、main 推送及标签构建会在托管 Windows 上运行 test-msi-lifecycle.ps1，使用固定摘要的 1.7.0 作为旧版，验收安装、升级、降级拦截和卸载后的配置保留。升级基线时同步维护版本和摘要。本地只传 -MetadataOnly。

### 1.8.0 专项复测

在隔离 Windows 登录会话、空剪贴板下运行跨进程测试。先确认无真实资料，测试会写入临时样本，清理仅限测试窗口持有的数据。其余测试用独立进程分别执行，避免热键和前台窗口竞争。

```powershell
$env:WOX_EMPTY_CLIPBOARD_TEST = '1'
try { cargo test --locked --offline isolated_batch_paste -- --ignored --nocapture }
finally { Remove-Item Env:WOX_EMPTY_CLIPBOARD_TEST }
cargo test --locked --offline paste_window_pair -- --ignored --nocapture
cargo test --locked --offline workflow_hotkey -- --ignored --nocapture
cargo test --locked --offline workflow::runner:: -- --ignored --test-threads=1
```

脚本专项使用本地临时测试文件，不改变 PowerShell 执行策略。真实 MSI 安装、升级和卸载仅在托管 Windows 验收。本机只做包元数据验证和管理解包。
