# 赛博仓鼠开发与发布

[返回首页](../README.md) · [本地开发](#开发与测试) · [浏览器插件](#浏览器插件) · [测试模型接口](#用-curl-单独测试) · [持续集成](#自动检查与试用包) · [发布正式版](#发布正式版) · [代码位置](#代码位置)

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
npm run build
```

- `npm test` 运行 Rust 和前端逻辑测试。模拟 AI 网关需要在本机回环地址监听，不使用真实服务或密钥。可选的 `cargo test --workspace --locked -- --ignored --test-threads=1` 会串行测试 macOS 临时剪贴板和维基百科、GitHub、Figma 和 Designeer 的公开网页及预览图。外站响应速度和访问限制会影响结果。
- `npm run test:ui` 使用 Playwright 在独立浏览器里测试打包后的界面。测试模拟 Tauri 通信，含 5,000 条收藏、启动期间更新、编辑冲突、批量导入、拖放与多选、备份和恢复、AI 任务、密钥状态及剪贴板弹窗。设置 `UI_ENGINE=webkit` 可改用已安装的 WebKit。
- `npm run build` 在 macOS 生成 `dist/CyberHamster.app` 并验证临时签名，未作 Apple 公证。Windows 生成当前用户安装包 `dist/CyberHamster_*_x64-setup.exe`（x64 构建）和免安装的 `dist/CyberHamster.exe`。如果还生成了 `WebView2Loader.dll`，直接运行时请把它与程序放在同一目录。Windows 默认不签名。参考 [Tauri Windows 安装程序](https://v2.tauri.app/distribute/windows-installer/)。
- `npm run icons` 从 `assets/hamster.png` 重新生成两端图标。

### 浏览器插件

开发时可直接加载 [extension](../extension/) 目录。[安装与连接说明](usage.md#浏览器收藏与阅读记录)涵盖了 Chrome 和 Edge。

运行 `npm run build:extension` 可在 `dist/reading-preview/` 生成本地 ZIP，解压后从浏览器加载。

Chrome 商店包用 `npm run build:chrome-store` 单独生成，详见[送审说明](../extension-store/README.md)。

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

### 自动检查与试用包

[Desktop checks](../.github/workflows/desktop.yml) 先核对版本号，再在 macOS 和 Windows 上运行格式检查、Clippy、单元测试和界面测试。

| 触发方式 | 双端检查 | 构建和验证安装包 | 公开发布 |
| --- | --- | --- | --- |
| 提交拉取请求，或向 `main` 推送未升版本的代码 | 是 | 否 | 否 |
| 在 Actions → Desktop checks 中手动点击 Run workflow | 是 | 是 | 否 |
| 向 `main` 推送更高的正式版本号 | 是 | 是 | 双端通过后发布 |

需要试用包时，手动运行工作流，在该次运行的 Artifacts 中下载，文件保留 7 天。macOS 提供通用版 DMG 和 ZIP，Windows 提供安装包和免安装版。完整构建会检查 Mac 的两种处理器架构和签名，并在 Windows 上分别验证安装版和免安装版的主窗口隐藏与再次启动恢复。

### 发布正式版

确定要发布时，执行 `npm run version:set -- X.Y.Z`（将 `X.Y.Z` 替换为高于当前版本的正式版本号），同步更新 npm、Tauri、Cargo 的清单和锁文件。可在 `.github/releases/vX.Y.Z.md` 补充中文更新说明，正文首段会显示在应用内。把功能改动和版本更新一起推送到 `main`，只需跑一轮双端检查。

- 仅当这次推送提高了版本号，且 macOS 和 Windows 测试、打包全部成功后，才会发布。拉取请求和手动构建不发布。
- 版本检查通过后，工作流在双端构建开始时给本次提交打上公开的 Git 标签。这样即使构建期间 `main` 的工作流发生变化，也能按原标签创建草稿，无需个人令牌。创建草稿和公开发布前都会核对远端标签指向的提交。构建失败时标签保留，官网和客户端仍提供上一个正式版。可以重跑原任务，若要改代码再发版，请使用更高的版本号。
- 发布任务使用仓库的 Actions Secrets `TAURI_SIGNING_PRIVATE_KEY` 和 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 为 macOS 通用更新包和 Windows 安装包签名。签名包含应用版本号，公钥在 `src-tauri/tauri.conf.json`。请单独备份私钥和密码。已安装的客户端依赖原公钥，请勿直接更换密钥。
- 发布任务跳过相同或更低版本。签名验证通过后，将四个手动下载包、macOS 的 `.app.tar.gz`、更新清单 `latest.json` 和 `SHA256SUMS.txt` 上传至草稿，逐项核对文件大小和 SHA-256 后再公开，并附上 GitHub 生成的发布说明。
- 上传中断时官网仍提供旧版。在原工作流中重跑失败的任务，可以继续上传同一提交的缺失文件。遇到标签冲突或校验失败时请先检查草稿，流程会保留现有文件。
- 官网和 README 使用 GitHub 最新正式版的固定下载地址。发布成功后，[Website](../.github/workflows/pages.yml) 读取最新正式版，将版本号写进静态页面并部署。访客无需在浏览器里请求 GitHub API。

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

应用使用 Rust、Tauri 2、TypeScript 和 SQLite。官网源码在 `docs/`，推送官网改动到 `main` 或发布新版后会通过 GitHub Actions 部署至 GitHub Pages。也可手动运行 Website 工作流。

- `crates/extract` 是独立的 Rust 解析库，域名和关键词表在 `src/rules.rs`。
- `src-tauri/src` 管理原生窗口、剪贴板、macOS 菜单栏、Windows 托盘、后台解析队列与存储。
- `ui/src` 包含收藏夹界面、交互和筛选逻辑。`ui/public` 存放小图标和海岸插画，图标源文件为 `assets/hamster.png`。
