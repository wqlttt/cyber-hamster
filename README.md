<img src="ui/public/mark.png" width="64" height="64" alt="">

# 赛博仓鼠 · CyberHamster

复制链接，点一下收藏。也可以一次导入浏览器书签和 Markdown 表格，把它们拖进收藏集，用关键词或拼音找回来。收藏库保存在本机，基础功能无需账号或密钥，支持 Windows 和 macOS。

**[官网](https://wqlttt.github.io/cyber-hamster/)** · [v0.6.0 发布说明](https://github.com/wqlttt/cyber-hamster/releases/tag/v0.6.0) · [所有版本](https://github.com/wqlttt/cyber-hamster/releases) · [反馈问题](https://github.com/wqlttt/cyber-hamster/issues)

## 下载

| 平台 | 直接下载 | 安装方式 |
| --- | --- | --- |
| Windows 10 / 11 x64 | [安装包 · EXE](https://github.com/wqlttt/cyber-hamster/releases/download/v0.6.0/CyberHamster-Windows-x64-Setup.exe) | 按提示为当前用户安装，推荐使用 |
| Windows 10 / 11 x64 | [免安装版 · ZIP](https://github.com/wqlttt/cyber-hamster/releases/download/v0.6.0/CyberHamster-Windows-x64-Portable.zip) | 完整解压后运行 `CyberHamster.exe` |
| macOS 12 或更高版本 | [通用版 · DMG（推荐）](https://github.com/wqlttt/cyber-hamster/releases/download/v0.6.0/CyberHamster-macOS-universal.dmg) | 打开 DMG，把 `CyberHamster` 拖入「应用程序」，支持 Apple 芯片和 Intel |
| macOS 12 或更高版本 | [通用版 · ZIP](https://github.com/wqlttt/cyber-hamster/releases/download/v0.6.0/CyberHamster-macOS-universal.zip) | 解压后把 `CyberHamster.app` 拖入「应用程序」，与 DMG 内的 App 相同 |
| Chrome / Edge（Windows 与 macOS） | [浏览器扩展 · ZIP](https://github.com/wqlttt/cyber-hamster/releases/download/v0.6.0/CyberHamster-Extension.zip) | 解压后在扩展管理页开启「开发者模式」，选择「加载已解压的扩展程序」指向解压目录 |

Windows 需要 WebView2，安装包可联网补装。安装程序支持简体中文和英文，应用界面为简体中文。Windows 版未签名，macOS 版使用临时签名，未经 Apple 公证。系统可能提示未知发布者或阻止打开。[下载 SHA-256 校验文件](https://github.com/wqlttt/cyber-hamster/releases/download/v0.6.0/SHA256SUMS.txt)

[![赛博仓鼠卡片视图，使用演示数据](docs/collection.webp)](https://wqlttt.github.io/cyber-hamster/)

## 开始使用

1. 默认开启「剪贴板提醒」和「联网解析」，可以分别关闭。复制一个公开 HTTP 或 HTTPS 网址，或一段抖音作品分享文本。右上角会出现提醒，点击「收藏」才会写入收藏库，忽略或等约 16 秒即可跳过。重复网址通常不再提醒，能补齐视频文案时会再次提示。
2. 在主窗口粘贴单条链接可以预览网址。粘贴多条链接或 Markdown 表格会打开导入预览。也可以点「添加链接 → 批量导入」，选择浏览器导出的书签 HTML 或文本文件。
3. 点卡片打开详情，编辑标题、分类、标签、文案及笔记，或重新解析。在左侧新建收藏集，把属于同一项目的链接拖进去。
4. 想找回收藏时，可以搜标题、站点、网址、描述、总结、标签、笔记和视频文案。标题、站点、分类、标签和视频作者还支持全拼或首字母，例如输入 `wjbk` 查找「维基百科」。

| 操作 | macOS | Windows |
| --- | --- | --- |
| 手动添加 | ⌘N | Ctrl+N |
| 搜索 | ⌘K 或 ⌘F | Ctrl+K 或 Ctrl+F |
| 设置 | ⌘, | Ctrl+, |
| 粘贴 | ⌘V | Ctrl+V |
| 多选时选中全部筛选结果 | ⌘A | Ctrl+A |
| 退出多选 | Esc | Esc |
| 恢复已关闭的主窗口 | 点 Dock 图标 | 单击系统托盘图标，或再次启动程序 |
| 完全退出 | ⌘Q | 右键单击托盘图标，选择「完全退出」 |

关闭主窗口后仍在后台运行。收藏只保存在本机，暂不提供跨设备同步。

## 浏览器扩展：一键收藏网页

配套浏览器扩展在网页上提供类似 UTags 的悬停标签：把鼠标移到链接、帖子标题或用户上，右侧出现仓鼠图标，点击即收藏到赛博仓鼠并显示结果卡片，可撤销；标签和笔记在扩展与桌面端**双向同步**（按毫秒时间戳后写入者生效）。在桌面端修改后，扩展每 30 秒刷新悬停标签。

1. 在桌面端打开「设置 → 浏览器扩展」，点击「一键连接浏览器」，默认浏览器会打开配对页，扩展自动保存连接码；也可以复制连接码手动粘贴到扩展的「连接设置」页。桌面端在本机 `127.0.0.1:47821` 提供仅限回环访问的本地服务，连接码用于鉴权。
2. 获取扩展：从 [Release](https://github.com/wqlttt/cyber-hamster/releases) 下载 `CyberHamster-Extension.zip` 并解压，或在仓库根目录运行 `npm run build:extension` 生成 `dist/CyberHamster-Extension.zip`（同时保留 `extension/dist/`）。在 Chrome / Edge 的扩展管理页启用「开发者模式」，选择「加载已解压的扩展程序」指向解压目录或 `extension/dist/`。
3. 打开扩展的「选项」可确认连接状态、手动同步或开关悬停收藏。
4. 在任意网页悬停链接，点击仓鼠图标立即收藏，右下角显示结果卡片并可「撤销」；已收藏的链接显示绿色 ✓，再次点击会静默取消收藏（移入桌面端回收站）。工具栏弹窗可收藏当前页面。桌面端未运行时，扩展会先暂存收藏，恢复后自动同步。

扩展复用 UTags 的站点规则思路，内置 V2EX、GitHub、YouTube、Bilibili、知乎、掘金、Hacker News、Reddit、X、微博、抖音、小红书、豆瓣等站点规则，其他网页的链接也可悬停收藏。连接码可在桌面端「设置 → 浏览器扩展 → 重置连接码」重新生成。当前提供 Chrome / Edge 的 Manifest V3 版本，Windows 与 macOS 均可使用。

## 批量整理

- **批量导入**支持粘贴多条网址，也支持 HTML、TXT、MD 和 TSV 文件（最多 8 MiB）。每批最多 2,000 条。Markdown 表格中的名称可用作标题，说明会存入笔记。在预览里选择条目和目标收藏集，已有网址会跳过。默认仅保存到本机，可以勾选联网补全网页信息和封面。批量导入不会自动调用 AI。
- **收藏集**最多嵌套 6 层，可以拖动调整层级。选中一条或多条收藏，拖到侧栏的收藏集或分类即可归组。点「多选」也能批量移动、改分类、增删或替换标签，以及加星或取消星标。
- **检查重复或失效链接**时，点工具栏的「…」或打开「设置 → 数据管理」。选择「查看疑似重复」，可核对忽略常见跟踪参数后相同的链接。手动运行「检查链接」会访问所选网址，仅将返回 404 或 410 的页面标为疑似失效。登录限制和网络异常会分开显示。两项检查都不会自动删除收藏。
- 误删后可立即**撤销**，或在「数据管理 → 回收站」中恢复收藏、笔记、总结和封面。清空回收站后无法撤销。

## 备份与恢复

在「设置 → 数据管理 → 备份与恢复」导出 JSON，可在另一台电脑导入。备份包含收藏、收藏集、笔记、封面和 AI 总结，不含回收站、模型服务设置及 API Key。文件为明文，大小上限 256 MiB，请妥善保管。如需回到浏览器，可单独导出包含标题和网址的 HTML 书签。

导入时默认合并，已存在的网址保留本机版本。也可以确认替换整个收藏库，应用会先备份现有收藏库，保留最近 3 份还原前备份。开启「自动备份到本机」后，应用运行时每隔 24 小时为非空收藏库备份一次，保留最近 7 份。关闭开关会保留已有文件。

## 收藏抖音视频

用抖音的「分享 → 复制链接」，保留整段分享文本。赛博仓鼠在本机识别作者、作品文案和话题，去掉分享口令和日期尾缀。只复制了网址时，可再粘贴带有同一网址的完整分享文本，补齐缺失的文案。搜索时也能使用作者名和文案中的关键词。

联网解析会尝试从公开页面读取作品信息和静态封面，不请求播放器中的视频流，不保存视频文件。点「打开原视频」回到原站观看。页面要求验证、登录或只提供动态内容时，可能无法取得封面或简介。在视频详情里可点「添加封面」选择本机图片，也可以在没有封面时按 ⌘V 或 Ctrl+V 粘贴截图。图片限 8 MiB，支持 JPG、PNG、WebP，应用只保存缩略图。手动添加的封面在重新解析时保留。

配置 AI 后，「文案总结」仅根据视频作品文案概括主题，不分析画面或音频，也不上传封面。没有文案时可点「补充文案」，也可在联网时点「重新获取作品信息」。手动修改或重新解析导致文案变化时，会清除旧总结并取消基于旧文案的任务。若在 0.2 版本已开启自动总结，请将开关关闭再打开以允许自动发送新视频的文案。

## 解析过程

| 阶段 | 处理方式 |
| --- | --- |
| 复制或输入 | 只在本机校验地址并检查重复项。根据域名、路径、语言和文件后缀初步识别。 |
| 确认收藏 | 立即写入 SQLite。关闭联网解析时，流程到此结束。 |
| 后台读取 | 访问目标网页，依次参考 Open Graph、Twitter Card、JSON-LD、网页标题、主标题和正文片段。网页上没有描述时尽量摘录原文，不生成摘要。 |
| 分类和标签 | 域名规则优先决定来源和常用分类。主题规则匹配标题、关键词和描述，为未知分类补充判断。自动标签上限为 5 个。 |
| 封面 | 下载网页声明的 HTTPS 图片，限制在 4 MiB 内，转成本地 JPEG 缩略图。可单独解码的动画 WebP 在读到完整首帧后停止下载。没有可用图片时显示站点标识。 |

例如，`https://zh.wikipedia.org/wiki/Wikipedia:%E9%A6%96%E9%A1%B5` 在离线状态下也能识别为「维基百科」，归入「知识学习」，附上「百科」「中文」标签。

网页请求最多读取 1 MiB，超时 12 秒。预览图在文字解析后独立下载，超时 20 秒。不会执行网站脚本或携带浏览器登录状态。登录墙、反爬验证、动态网页和不稳定的网络都可能导致信息不完整，原链接仍可打开。对仅供内部访问的主机、含账号密码的 URL 和非网页协议会拒绝添加。

## 可选的一句话总结

1. 打开「AI 配置」，添加支持 [Messages](https://platform.claude.com/docs/en/api/messages/create) 的服务，填写服务地址、模型 ID 和 API Key。请求路径默认是 `/v1/messages`，也可以直接粘贴完整的 Messages 地址。远程服务须使用 HTTPS，本机回环地址也可使用 HTTP。
2. 按服务要求选择 `x-api-key` 或 `Authorization: Bearer`。模型 ID 默认是 `claude-opus-5-5`，请按自己的服务修改。可以为不同配置单独选择非流式 JSON 或[流式 SSE](https://platform.claude.com/docs/en/build-with-claude/streaming)。两种方式都能调用工具。应用收到完整回复后再保存总结。
3. 「测试连接」只请求一次普通消息。展开「检测接口能力」，点击「开始检测」可以对比两种响应方式的消息、网页读取和客户端工具回传。测试用的是 `https://example.com/` 和临时随机验证码，不发送收藏、笔记或自定义提示词。最多发出 8 次请求，可能计费。显示「需应用代读」表示模型请求客户端读取网页，建议使用智能总结。
4. 保存并启用后，在收藏详情点击「生成总结」。结果会标明依据，例如「本机正文」「应用代读」或「根据网站简介」。可搜索总结里的关键词。视频只根据作品文案总结。

| 网页读取方式 | 服务会收到什么 |
| --- | --- |
| 智能总结（新配置默认） | 优先发送本机提取的标题和正文。没有可用正文时发送网址，尝试由服务读取。网页读取未完成且有可用的网站简介时，用标题和简介概括用途，并标明依据。最多两次请求。 |
| 模型读链接 | 发送去掉锚点的网址，保留查询参数。服务需要支持 [Web fetch](https://platform.claude.com/docs/en/agents-and-tools/tool-use/web-fetch-tool)。可单独允许应用代读及发送正文重试，默认关闭。 |
| 本机提取正文 | 仅发送本机提取的标题和正文，合计最多 12,000 个字符。不另附网址，正文不足时跳过模型请求。 |

本机优先解析常规正文，也会识别部分动态网页已随 HTML 发来的内容，例如有明确展示指令的 React 分段和明确标为公开的 JSON-LD 文章正文。不会执行网页脚本或使用浏览器登录状态。只有脚本运行后才会从其他接口加载的内容仍可能读不到。

模型请求应用代读时，只有已授权的模式会回传内容。应用只处理与当前收藏网址匹配的单个读取请求，最多回传一次，拒绝额外工具和其他网址。未允许自动发送正文时，可在网页读取失败后点「改用本机提取正文」单次重试。认证失败、限流、模型拒绝或输出被截断时，不自动更换读取方式重试。重试可能再次计费。

升级后保留已有服务的读取方式、响应设置和授权。要改为智能总结，进入「AI 配置」编辑对应服务。「收藏后自动总结」默认关闭，只用于开启后确认的新收藏。切换服务、修改当前服务的地址、读取方式或自动正文回退选项后，需要重新开启。

关闭「联网解析」会取消等待中和进行中的解析、封面、总结与整理任务。已经发出的请求无法撤回。生成失败或流式回复中断会保留原收藏和上次成功的总结。总结与网页描述分别保存。

### AI 整理和批量任务

- 收藏详情中的「AI 整理」会给出标题、分类和标签建议。逐项对照原文，勾选后再应用。网页整理只发送标题、来源和简介，视频只发送文案。
- 「多选 → 更多」可以批量总结或整理。默认跳过已有的成功总结，可以勾选重新生成。批量整理会直接应用建议，跳过手动改过的字段。两种任务均需确认，最多同时处理 2 条。可以停止后续任务，在「数据管理 → AI 失败项」中查看并重试。
- 「AI 配置」里的「收藏后自动整理」与自动总结可以分别开启。自动整理同样保留手动编辑，每条会额外请求一次模型，可能计费。

### 用 cURL 单独测试

`examples/summarize.sh` 使用 Bash、jq 和 curl。下面的预览命令只输出请求体，不联网。默认使用中文维基百科首页。

```sh
./examples/summarize.sh --dry-run
printf '%s' '需要总结的网页正文' | ./examples/summarize.sh --text --dry-run
```

实际调用时，将下方的示例地址替换为自己的服务地址。按提示输入密钥，终端不会显示密钥。脚本独立于桌面端配置，不读取钥匙串。

```sh
CH_BASE_URL='https://api.example.com' ./examples/summarize.sh
```

可以用环境变量 `CH_PATH`、`CH_MODEL`、`CH_AUTH`（`api_key` 或 `bearer`）调整配置。脚本也可从已设置的 `CH_API_KEY` 读取密钥。

## 本地数据及隐私

- 剪贴板提醒只处理开启后新复制的独立网址和可识别的抖音作品分享文本，跳过标记为敏感、临时或文件的剪贴板项目。macOS 15.4 及以上对普通文本先使用系统的链接模式检测。Windows 根据剪贴板序列号检查变化，读取有限长度的 Unicode 文本，忽略文件列表和带有排除监控或禁止历史记录等标记的内容。关闭提醒后停止检查剪贴板。
- 收藏网址按原意保留查询参数和锚点。联网解析会请求目标站点、重定向地址和预览图来源，私密分享链接请谨慎保存。
- 标题、链接、笔记、分类、标签、偏好与缩略图保存在 `library.sqlite3`。macOS 数据目录为 `~/Library/Application Support/app.cyberhamster.desktop/`，Windows 为 `%LOCALAPPDATA%\app.cyberhamster.desktop\`。数据库没有额外加密。使用应用内的 JSON 备份无需退出。手动复制整个数据目录前，请先完全退出应用。
- 调试版使用数据目录内的 `development` 子目录。以前调试版与正式版共用的数据留在原目录，不会自动搬迁。每个目录只允许一个实例写入。
- 总结、生成依据和模型名称保存在收藏库里，完整的提取正文不单独存储。模型服务配置和自定义提示保存在同一目录的 `profiles.sqlite3`。
- API Key 默认只在本次运行的内存中保留，完全退出后需要重新填写。在「AI 配置」中编辑对应服务，可选择将 Key 保存到 macOS 钥匙串或 Windows 凭据管理器。Key 不写入 SQLite 或收藏备份，更换服务请求地址后需要重新填写。
- 完全相同的规范化网址只存一份。编辑表单只提交改动的字段。重新解析会保留手动改过的标题、分类、标签、文案及封面。后台写入失败可在详情中查看并重试。
- 浏览器扩展桥接服务只监听 `127.0.0.1:47821`，除 `/ping` 外所有接口都需要连接码。连接码保存在本机 `library.sqlite3` 的 `bridge_meta` 表中，不会随备份导出。扩展只把收藏网址、标题、标签和笔记发送到本机服务，不上传第三方；删除收藏时会在本地记录墓碑时间戳，用于让扩展移除对应悬停标签。

## 开发与测试

使用 Rust 稳定版和 Node.js 22.13+。macOS 需要 Xcode 命令行工具。Windows 推荐使用 x64 MSVC 版 Rust，安装 Microsoft C++ Build Tools 时选择「使用 C++ 的桌面开发」，并安装 WebView2 Runtime。详见 [Tauri 开发环境要求](https://v2.tauri.app/start/prerequisites/)。

```sh
npm ci
npm run dev
```

在项目根目录执行以下命令。Windows 可直接在 PowerShell 中执行。

```sh
npm test
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
npx playwright install chromium
npm run test:ui
npm run build:extension
npm run build
```

- `npm test` 运行 Rust 和前端逻辑测试。模拟 AI 网关需要在本机回环地址监听，不使用真实服务或密钥。可选的 `cargo test --workspace --locked -- --ignored --test-threads=1` 会串行测试 macOS 临时剪贴板和维基百科、GitHub、Figma 和 Designeer 的公开网页及预览图。外站响应速度和访问限制会影响结果。
- `npm run test:ui` 使用 Playwright 在独立浏览器里测试打包后的界面。测试模拟 Tauri 通信，含 5,000 条收藏、启动期间更新、编辑冲突、批量导入、拖放与多选、备份和恢复、AI 任务、密钥状态及剪贴板弹窗。设置 `UI_ENGINE=webkit` 可改用已安装的 WebKit。
- `npm run build` 在 macOS 生成 `dist/CyberHamster.app` 并验证临时签名，未作 Apple 公证。Windows 生成当前用户安装包 `dist/CyberHamster_*_x64-setup.exe`（x64 构建）和免安装的 `dist/CyberHamster.exe`。如果还生成了 `WebView2Loader.dll`，直接运行时请把它与程序放在同一目录。Windows 默认不签名。参考 [Tauri Windows 安装程序](https://v2.tauri.app/distribute/windows-installer/)。
- `npm run build:extension` 用 esbuild 把扩展打包到 `extension/dist/`，并生成仅含加载所需文件的 `dist/CyberHamster-Extension.zip`。工作流 [Desktop checks](.github/workflows/desktop.yml) 会把该 ZIP 一并放入 `release/` 上传为构建产物。
- `npm run icons` 从 `assets/hamster.png` 重新生成两端图标。工作流 [Desktop checks](.github/workflows/desktop.yml) 在 macOS 和 Windows 上执行检查。Windows 会分别验证安装版与免安装版的主窗口隐藏和再次启动恢复。`main` 的代码变更及手动触发的构建会保留 7 天下载包，macOS 同时提供通用版 DMG 和 ZIP，Windows 包括安装包和免安装版，两端都附带浏览器扩展 ZIP。

### 制作 macOS 安装盘

在 macOS 14 或更高版本上使用 Python 3.11+。完成 `npm ci` 和 `npx playwright install chromium` 后，在项目根目录运行以下命令。若已有通用版 `dist/CyberHamster.app`，可以跳过前两行。

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
npm run build -- --target universal-apple-darwin
python3 -m venv dist/dmg-env
dist/dmg-env/bin/python -m pip install --require-hashes --only-binary=:all: -r scripts/dmg/requirements.txt
PATH="$PWD/dist/dmg-env/bin:$PATH" npm run dmg
```

生成的 `dist/CyberHamster-macOS-universal.dmg` 会自动以只读方式挂载，检查签名、App 文件和「应用程序」快捷方式后弹出。可用 `npm run dmg -- /路径/CyberHamster.app` 打包指定副本。若 App 只有一种架构，文件名会标明 `arm64` 或 `x86_64`。

### Windows 手动验收

1. 安装后启动，复制独立网址和完整抖音分享，确认提示在当前屏幕内出现、不会抢走输入焦点，忽略和超时都能隐藏。关闭提醒后复制网址，再打开提醒，确认旧内容不触发提示。
2. 手动添加、搜索、复制链接并打开默认浏览器。检查从应用复制的链接不会再次弹出。用视频详情选择封面，检查卡片与详情一致。
3. 关闭主窗口后，分别通过托盘和再次启动恢复。确认仅有一个主窗口。用托盘菜单完全退出，再启动并核对收藏与偏好。

### 代码位置

应用使用 Rust、Tauri 2、TypeScript 和 SQLite。官网由 GitHub Pages 直接部署 `main` 分支的 `docs/`，不需要单独构建。

- `crates/extract` 是独立的 Rust 解析库，域名和关键词表在 `src/rules.rs`。
- `src-tauri/src` 管理原生窗口、macOS 与 Windows 剪贴板、Windows 托盘、后台解析队列与存储。
- `ui/src` 包含收藏夹界面、交互和筛选逻辑。`ui/public` 存放小图标和海岸插画，图标源文件为 `assets/hamster.png`。
- `extension/` 是配套的浏览器扩展（Manifest V3），`src/shared.js` 负责 URL 规范化，`src/content.js` 实现悬停收藏、结果卡片与再次点击取消收藏，`src/background.js` 负责与本地桥接同步和离线队列，`src/options.js`、`options.html`、`src/popup.js` 与 `popup.html` 提供连接设置和工具栏弹窗。`npm run build:extension` 用 esbuild 打包到 `extension/dist/`，并用 `scripts/package-extension.mjs` 生成发布用 ZIP。
- `src-tauri/src/bridge.rs` 与 `src-tauri/src/store/bridge.rs` 实现仅监听回环地址的本地桥接服务，使用连接码鉴权，提供 `/ping`、`/status`、`/save`、`/sync` 与 `/bookmarks` 接口。
