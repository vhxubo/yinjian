# 隐笺

基于 **Tauri 2.0 + TypeScript + Vue 3 + Tailwind CSS 4** 的跨平台桌面隐写笔记。
提供 **普通 / 盲打 / 伪装** 三种模式：普通模式文字正常可见；盲打模式全透明；伪装模式在文字下方绘制等长日志/配置/文章文案。复制时始终输出原文。
正文自动落盘到本地文件，正常退出或异常关闭后，下次启动自动恢复。
标题栏下方是 **多标签（tab）**：可同时开多个笔记，各自记着自己的展示模式（普通/盲打/伪装），切回来还是上次那个；双击标签重命名，退出重开后全部自动恢复。
支持全局快捷键：显示/隐藏、**按住查看原文（按下显示全部原文，松开立即隐藏）**、一键安全。

## 环境要求

| 项 | 版本 |
| --- | --- |
| Node.js | ≥ 20.19 |
| Rust | ≥ 1.94（全局快捷键与剪贴板插件要求） |
| Windows | MSVC C++ 生成工具 + Edge WebView2 Runtime |
| macOS | Xcode Command Line Tools |
| Linux | `webkit2gtk-4.1`、`libayatana-appindicator3` 等 Tauri 系统依赖 |

## 从零初始化

```bash
# 1. 创建项目（本仓库已是初始化后的结果）
pnpm create vite@latest yinjian -- --template vue-ts
cd yinjian

# 2. 安装前端依赖
pnpm add @tauri-apps/api @tauri-apps/plugin-clipboard-manager @tauri-apps/plugin-global-shortcut
pnpm add -D @tauri-apps/cli tailwindcss @tailwindcss/vite

# 3. 初始化 Tauri 2（交互式填写 productName / identifier）
pnpm tauri init

# 4. 添加 Rust 插件（也可用 pnpm tauri add）
cd src-tauri
cargo add tauri --features tray-icon
cargo add tauri-plugin-global-shortcut tauri-plugin-clipboard-manager serde_json
cargo add serde --features derive
cd ..

# 5. 开发 / 打包
pnpm tauri dev
pnpm tauri build
```

> 本仓库已包含 `src-tauri/capabilities/default.json`、`tauri.conf.json`、托盘/快捷键/剪贴板实现与图标，可直接执行第 5 步。

## 目录结构

```text
隐笺/
├── index.html
├── package.json
├── tsconfig.json
├── vite.config.ts                 # Vite 5173 固定端口（127.0.0.1）+ Vue + Tailwind v4 插件
├── src/
│   ├── main.ts
│   ├── style.css                  # Tailwind 入口 + 透明文字/透明选区/等宽对齐层
│   ├── App.vue                    # 主布局、复制/清空、tab 快捷键、Esc 关闭设置、全局 copy 兜底
│   ├── components/
│   │   ├── TitleBar.vue            # 自绘标题栏：拖拽区、模式切换、动作、最小化/隐藏
│   │   ├── NoteTabs.vue           # 多笔记标签栏：切换 / 新建 / 关闭 / 双击重命名
│   │   ├── ModeSwitch.vue         # 普通 / 盲打 / 伪装三态切换
│   │   ├── PlainInput.vue         # 模式一：普通可见输入框
│   │   ├── BlindInput.vue         # 模式二：透明输入框
│   │   ├── MimicInput.vue         # 模式三：透明输入层 + 伪装展示层
│   │   ├── RevealOverlay.vue      # 按住快捷键时覆盖展示全部原文
│   │   ├── ToggleSwitch.vue       # 设置面板用的轻量开关
│   │   └── SettingsPanel.vue      # 伪装模板、偏移、快捷键、隐私策略、存储位置、更新
│   ├── composables/
│   │   ├── useNote.ts             # 单例状态：多笔记列表 / 当前 tab / 模式 / 主题 / 隐私策略 / 磁盘恢复与落盘
│   │   ├── usePrivacyGuard.ts     # 空闲自动隐蔽 + 窗口失焦切盲打
│   │   ├── useTauriBridge.ts      # 托盘与快捷键事件监听、启动恢复、退出前保存
│   │   └── useUpdater.ts          # 更新检查/下载/安装、24 小时自动检查与进度状态
│   └── lib/
│       ├── mimic.ts               # 按长度 + 字符宽度循环映射伪装文案
│       └── clipboard.ts           # 原文复制：clipboardData → 后端 write_secret → 插件兜底
└── src-tauri/
    ├── Cargo.toml
    ├── build.rs
    ├── tauri.conf.json            # 窗口尺寸、frontendDist、bundle 图标
    ├── capabilities/default.json  # 权限声明（见下）
    ├── icons/                     # 32/128/256 PNG、ico、icns
    └── src/
        ├── main.rs
        └── lib.rs                 # 托盘菜单、关闭到托盘、全局快捷键、剪贴板（含延时自清）、多笔记文件存储
```

## 关键实现

### 多标签笔记
- 标签栏 `NoteTabs.vue` 在标题栏正下方，每个 tab 对应 `notes[]` 里的一条笔记；`activeId` 指向当前编辑的笔记。
- `realText` 是**按当前 tab 计算的 computed**（读 = 当前笔记正文，写 = 写回当前笔记），所以普通/盲打/伪装三个输入组件一行代码没改，切换 tab 就等于换掉整份正文。
- **模式跟着笔记走**：`mode` 同样是按当前 tab 计算的 computed，存在 `note.mode` 里。切到别的 tab 就换成那条笔记上次的模式，切回来还是原来那个；新建笔记沿用它所在时刻的模式，不会突然跳回普通。
- 操作：`+` 或 `Ctrl/Cmd+T` 新建；`Ctrl/Cmd+W` 关闭当前（只剩一个时提示并保留）；`Ctrl/Cmd+Tab` 循环、`Ctrl/Cmd+1…9` 直接跳；中键点击 tab 也能关闭。
- 标签文字：**只显示手动标题，没命名就显示「笔记 N」**（N 为当前顺序）。绝不从正文取内容 —— 标签栏一直可见，拿正文当标题等于把原文露在外面。
- 双击 tab 原地改名（Enter 提交 / Esc 取消 / 失焦提交），清空标题即回到「笔记 N」。
- 各笔记的正文与模式互不影响，清空、复制原文、按住查看、伪装映射都只作用于当前 tab；隐私策略、伪装模板仍是全局设置。

### 三种模式
- **普通**：`PlainInput.vue` 就是一个正常 textarea，文字可见、可选中、可拖拽，适合日常记录。
- **盲打**：`color` / `-webkit-text-fill-color` / `::selection` 前景背景全部 `transparent`，选中/高亮时同样不显示真实文本。
- **伪装**：textarea 仍持有 `realText`（透明）；下层 div 绘制 `buildMimicText(realText)`。
- 三种模式共用同一个 `realText` 与 `.editor-layer` 排版，切换模式不会丢字、不会错位；每个 tab 各自记住自己的模式，托盘菜单按当前 tab 的模式「普通 → 盲打 → 伪装」轮转。

### 文本存储与恢复
- 全部笔记写到配置目录下的 `notes.json`（Windows 为 `%APPDATA%\com.vhxubo.yinjian\notes.json`），结构为 `{ version: 2, activeId, notes: [{ id, title, text, mode, createdAt, updatedAt }] }`，设置面板可直接看到路径。
- **改名迁移**：identifier 先后为 `com.blanknote.app` → `com.vhxubo.veilnote` → `com.vhxubo.yinjian`。新目录为空时按由近到远回退读取旧目录的 `notes.json`（含备份/v1 文件）；快捷键配置与 localStorage 的 `veilnote:*` / `blanknote:*` 键同样回退读取。升级无需手动搬数据。
- **原子写入**：先写 `notes.json.tmp` 并 `sync_all` 刷盘，再 `rename` 覆盖正式文件。进程被强杀时磁盘上只会是完整的旧版或新版，不会出现半截 JSON。
- **上一版备份**：每次覆盖前把旧文件复制成 `notes.bak.json`；主文件损坏（外部写坏、解析失败）时自动回退到备份。
- **v1 迁移**：`notes.json` 不存在时读旧的单笔记 `note.json` / `note.bak.json`，装成一条笔记返回，前端随后写回 `notes.json`；旧 localStorage 里的 `yinjian:text` 同样会被迁移，`yinjian:mode` 则用来给没有 `mode` 字段的旧笔记补齐模式。
- **坏数据收敛**：重复/为空 id 重新生成，`activeId` 指向不存在的笔记时回落到第一条，保证永远至少一个 tab。
- **落盘时机**：前端把整份快照推给后端内存（120ms 节流），后台线程每 400ms 检查脏标记并原子写文件；窗口失焦、切后台、页面卸载时立即保存；托盘「退出应用」和 `RunEvent::Exit` 再补一次全量保存。因此正常退出不丢字，异常关闭最多丢约 400ms 内的输入。
- **启动恢复**：前端先同步读 localStorage 兜底渲染，随后 `load_notes` 读回文件；**文件优先于 localStorage**，仅在文件为空时把旧 localStorage 内容迁移成文件。恢复完成后会提示「已恢复上次内容」。
- localStorage 仍然写一份镜像（`yinjian:notes`），供浏览器预览（`pnpm dev`）与极端情况兜底。

### 隐形与对齐细节
- 选中态规则按伪元素拆开写：`::selection` 与 `::-moz-selection` 不能放在同一选择器列表中，否则 Chromium/WebView2 会因无法识别的伪元素丢弃整条规则，导致全选出现蓝底白字。
- 禁用拖拽选中（`@dragstart.prevent` + `-webkit-user-drag: none`），避免拖拽预览泄露文字。
- `caret-color` 保留可见闪烁光标；`spellcheck=false` 防止波浪线泄露。
- 原生 textarea 持有真实文本，Ctrl/Cmd+A → Ctrl/Cmd+C 复制完整原文。

### 伪装文案
- 按 **UTF-16 单元 1:1** 映射：宽字符取中文源、窄字符取 ASCII 源、换行原位保留。
- 两层共用 `.editor-layer`（等宽字体、行高、padding、白空格策略），滚动同步，光标与字符逐字对齐。
- IME：组合期间的临时文本不提交；`compositionend` 用最终 value 更新 `realText`。
- 输入、退格、选区替换、粘贴、剪切全部交给原生 textarea，天然不错位、不丢字。
- `copy` / `cut` 事件被拦截，写入剪贴板的永远是原文；后端 `write_secret` 避免进入剪贴板历史。

### 隐私兜底（空闲自动隐蔽 / 失焦切盲打 / 剪贴板自清）
三个开关都在设置面板「隐私」区块，存 localStorage 的 `yinjian:privacy`，缺字段或值越界会收敛回默认（5 分钟 / 开 / 30 秒）。三项都**只对当前 tab 生效**，且只在它处于普通模式时动手：盲打与伪装本身不显示原文，再切一次只会打断用户。

- **空闲自动隐蔽**（`usePrivacyGuard.ts`）：`pointerdown` / `pointermove` / `keydown` / `wheel` / `input` / `touchstart` / `focus` 任意事件都算「人还在」，每 5s 比对一次最后活动时间；超过 N 分钟仍停在普通模式就 `setMode('blind')`，并弹一句「已闲置 N 分钟，自动切到盲打」。
  - 按住查看原文期间不抢（否则覆盖层会被强行撤掉）；页面处于 hidden 时不判断，回到前台重新起算，避免刚切回来就被判成闲置。
  - 走的是和手动切换同一个 `setMode`，所以托盘状态、磁盘持久化、后端镜像都一致。
- **失焦立即切盲打**：`window.blur` 后等 150ms 再确认 `isVisible()` 为真且未最小化，才切盲打 —— 隐藏到托盘、最小化也会触发 blur，但那不是泄露面，不该平白改模式。
- **复制后延时清除剪贴板**：`copy_to_clipboard(text, clearAfterSeconds)` 写入后起一个后端线程，到点**先读回剪贴板**，只有内容仍然是这次写进去的原文才 `clear()`。
  - `clipboard_seq` 令牌保证连续复制时只有最后一次的任务有效；`clear_clipboard` 与「一键安全」也会让排队任务作废。
  - 比较时忽略 `\r`：Windows 剪贴板会把 `\n` 存成 `\r\n`，不归一化会误判成「内容已变」而永不清除。
  - 剪贴板里是图片/文件、系统拒绝读取、或用户中途复制了别的内容 → 一律放过，宁可不清也不误删。
  - 清除在 Rust 线程里完成，窗口隐藏或页面挂起时照常生效；清完 emit `yinjian://clipboard-cleared`，前端提示「剪贴板已自动清除」。浏览器预览（`pnpm dev`）没有这条能力。

### 托盘与快捷键
- 关闭按钮 → `WindowEvent::CloseRequested` 拦截并隐藏窗口；托盘“退出应用”才真正 `app.exit(0)`。
- 窗口无系统边框（`decorations: false`），标题栏由 `TitleBar.vue` 自绘：`data-tauri-drag-region` 负责拖动与双击最大化，按钮区可点击；右上角为最小化与“隐藏到托盘”。
- 左键点击托盘图标直接显示并聚焦窗口；右键弹出菜单。
- 托盘菜单：显示/隐藏窗口、查看原文（5 秒后自动隐藏）、切换模式（当前笔记：普通/盲打/伪装）、新建笔记、清空当前笔记、一键安全、退出应用。
- 默认快捷键：
  | 快捷键 | 作用 |
  | --- | --- |
  | `Alt+Shift+B` | 显示 / 隐藏窗口 |
  | `Alt+Shift+P` | 按住查看原文：按下显示全部原文，松开立即隐藏 |
  | `Ctrl+Shift+H` | 一键安全（清剪贴板 + 切回盲打 + 隐藏） |
- 应用内 tab 快捷键（不需要全局注册，窗口有焦点时生效）：`Ctrl/Cmd+T` 新建、`Ctrl/Cmd+W` 关闭当前、`Ctrl/Cmd+Tab` 循环切换（加 Shift 反向）、`Ctrl/Cmd+1…9` 跳到第 N 个。
- 设置面板可修改三条全局快捷键，并持久化到配置目录（`shortcuts.json`，缺字段时回退默认值）。
- 按住查看原文：`bind_shortcuts` 同时处理 `ShortcutState::Pressed` 与 `Released` —— 按下 `start_reveal`（窗口没显示先 `reveal_window` 亮出来，再 `emit` `yinjian://reveal-start`），松开 `end_reveal`（`emit` `yinjian://reveal-end`，窗口原本是隐藏的就重新隐藏）。
- 覆盖层在 `RevealOverlay.vue`：`z-40` 铺满编辑区、底色近乎不透明并带模糊，盖住透明输入层与伪装层；文字直接读 `realText`，所以盲打/伪装两种模式都能看到原文。字号按内容高度自适应（14px 起，最低 8px），让整篇原文一屏放下；极端长文本缩到下限仍放不下时自动切换为可滚动查看。松开即 `v-if` 移除，不加离场过渡，避免文字残留。
- 状态用 `AppState.reveal_active` + `reveal_seq` 双保险：连续按下不会把“原本隐藏”误记成“原本可见”；每次开始/结束都自增 `reveal_seq`，30 秒兜底线程只在令牌未变时才收起，防止松开事件丢失导致原文一直亮着。
- 前端额外兜底：窗口 `blur` 且已展示超过 600ms 时调用 `end_reveal_command` 立即收起（刚显示时的失焦抖动会忽略）。
- 「看不见」的三类成因都已处理：`reveal_window` 先 `unminimize` 再 `show`（最小化状态也能亮出来）、窗口落在屏幕外时自动 `center`、查看原文期间临时 `set_always_on_top(true)` 保证不被前台窗口压住，结束时复位。
- 调试：dev 构建会把快捷键注册结果、`reveal` 的 visible/minimized/pos、`reveal: start/end` 与超时记录到配置目录 `debug.log`（release 不写）。

### 权限声明（`src-tauri/capabilities/default.json`）
- 核心：`core:default`、`core:window:allow-show/hide/close/minimize/toggle-maximize/start-dragging/set-focus/is-visible`、`core:app:allow-exit/app-hide/app-show`、`core:event:default`
- 插件：`global-shortcut:allow-is-registered/register/unregister`、`clipboard-manager:allow-write-text/clear`、`updater:default`、`process:default`

## 运行与打包

```bash
pnpm tauri dev              # 开发模式（同时启动 Vite 5173 与 Rust）
pnpm tauri build            # 生成安装包：src-tauri/target/release/bundle/
pnpm tauri build --no-bundle  # 只生成 exe，不生成 MSI/NSIS（无需 WiX）
pnpm build                  # 仅前端类型检查 + 构建
pnpm typecheck              # 仅类型检查
```

> Windows 上生成 MSI 需安装 WiX Toolset 3/4；生成 NSIS 安装包需 NSIS。国内网络可将 `RUSTUP_DIST_SERVER` 设为 `https://mirrors.tuna.tsinghua.edu.cn/rustup` 后安装 Rust。

## GitHub Actions 发布与在线更新

| 工作流 | 触发 | 作用 |
| --- | --- | --- |
| `.github/workflows/ci.yml` | `main` 分支 push / PR / 手动 | 前端 `typecheck` + `build`，Rust `cargo test` |
| `.github/workflows/release.yml` | `v*` tag push / 手动 | 多平台打包并发布到 GitHub Release，生成更新清单 `latest.json` |

发布流程：

1. 确认 `src-tauri/tauri.conf.json` 与 `package.json` 的版本一致，打 tag：`git tag v0.1.0 && git push origin v0.1.0`。
2. 也可在 Actions 页手动运行 `Release`（`workflow_dispatch`）；此时 action 会按 `v__VERSION__` 自动创建 tag。
3. 矩阵依次构建 Windows NSIS、Linux AppImage、macOS arm64/x64 `.app`，并把安装包、`.sig` 和 `latest.json` 上传到同一个 Release。
4. 应用启动时静默检查一次（24 小时节流）；设置面板「更新」和托盘「检查更新」可手动触发。发现新版本后展示发行说明、下载进度，安装完成提示重启。

签名密钥：

- 公钥已写入 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`，可公开。
- 私钥**不能入库**，必须配置为仓库 Secret `TAURI_SIGNING_PRIVATE_KEY`；若生成时设置了密码，再加 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。
- 重新生成密钥：

  ```bash
  pnpm tauri signer generate --ci -w ~/.tauri/yinjian.key
  gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/yinjian.key
  ```

- 私钥丢失后无法再给已发布用户推送更新，请妥善备份。

> 更新检查读取 `https://github.com/vhxubo/yinjian/releases/latest/download/latest.json`。仓库必须可匿名读取 Release 资源；私有仓库需要改用公开镜像或带鉴权的更新代理。

## 说明

- 伪装文案只是视觉掩护，**不是加密**；系统截图、内存抓取或剪贴板历史仍可能泄露内容。
- 笔记文件 `notes.json` 是**明文**存储，方便手动备份与找回，也意味着能读磁盘的人就能读到全部 tab 的内容；敏感场景请自行加密磁盘或改用密码管理器。
- 想手动找回/备份：设置面板「存储」里能看到完整路径，直接复制 `notes.json` 即可；`notes.bak.json` 是上一版，旧版单笔记文件 `note.json` 会在升级后保留。
- `write_secret` 在支持的平台上会提示剪贴板管理器不要记录；不支持时自动回退到普通写入。
- 剪贴板延时清除只清「当前剪贴板」：已经被 Windows 剪贴板历史、云同步或第三方剪贴板工具记录下来的条目不会跟着消失；那类工具仍需自行关闭历史功能。
- 浏览器预览（`pnpm dev`）下 Tauri 能力不可用，复制会退回 `navigator.clipboard`，托盘/快捷键无效，笔记只写 localStorage。
- 自动化测试：`cd src-tauri && cargo test`（覆盖多笔记原子写入、Unicode 往返、备份回退、v1 迁移、id 修复、模式轮转）。
