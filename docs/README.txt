Wox Rust 标准版 0.2.0 · Windows x64
====================================
解压到固定目录，保留 Everything64.dll 和程序在同一目录。退出此前的 Rust 实例，双击 wox-rust.exe。程序驻留托盘。文件混搜需要另行安装并运行 Everything，缺少它仍可搜索程序。本版本未签名。

快速开始
  Ctrl + Alt + Space   唤起或隐藏。原版 Wox 仍可保留 Alt + Space。
  ↑ ↓ / Tab / Shift+Tab  选择。PageUp / PageDown 翻页。Enter 或单击打开。
  Alt + 1…9           按候选列表序号打开
  Ctrl + O / Shift + Enter / 右键  操作菜单，可按查询置顶、定位、复制路径
  Ctrl + H             历史。回车仅恢复查询。Esc 返回或隐藏
  F1                   设置。热键冲突时通过托盘右键进入
  F2 / F5              拼音开关 / 重建程序索引
  F6 / F7              切换历史记录 / 确认清空历史和使用次数

试试这些输入
  ext:pdf              搜索 PDF 文件。普通输入同时查程序和文件
  (12+3)*4             回车复制结果
  https://example.org  交给默认浏览器
  ?                    查看网页搜索源。g Rust 或 wiki Rust 回车打开
  > echo hello         以当前权限执行 CMD，窗口保留。请检查命令后再执行。
                       Ctrl + O 可选择管理员运行，需系统授权。
  settings / reindex / exit    设置 / 重建索引 / 退出

设置和迁移
  每行一个搜索模板，例如 doc https://docs.rs/releases/search?query={q}
  导入入口分别读取 Wox 1.4 基础设置和搜索模板。先预览，再编辑，保存才生效。
  同名模板保留新版值，导入不会替换原版热键、自启、历史或管理员权限。
  如需使用 Alt + Space，先释放原版绑定，再在新版设置中修改。

数据和回退
  新版数据位于 %LOCALAPPDATA%\WoxRust。settings.json 为配置，settings.bak 为上次有效备份，
  apps.v1 为程序索引，records.sqlite 保存本地历史、使用次数和置顶。
  要回退，请先关闭新版登录启动并保存，从托盘选择 Exit，再运行原版。
  更换程序目录前也请关闭登录启动。退出后可删除便携目录，用户数据独立保留。
  依赖及许可详见 THIRD-PARTY.txt。

自定义程序目录
  F1 → 程序目录 → 添加目录，也可直接填写绝对路径，每行一个。删除对应行即可移除，保存后后台刷新。
  默认向下扫描 2 层，0 只查当前目录，最多 8 层。支持 exe、lnk、bat、appref-ms。跳过不可访问的目录和重解析点。
  排除项按文件名或文件夹名匹配，不区分大小写，* 匹配任意文本。例如 unins*.exe。仅作用于自定义目录，不影响系统程序来源或 Everything。
  建议仅添加可信的小型程序目录。新增程序后按 F5 刷新。
