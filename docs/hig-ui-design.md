# Ara GUI 设计文档（依据 Apple 人机界面指南）

> 来源：Apple Developer《人机界面指南》中文站（design-principles、color、typography、layout、materials、accessibility、dark-mode、designing-for-macos、windows、buttons、text-fields、alerts、feedback 等章节）与 `apple-design` 技能（WWDC *Designing Fluid Interfaces*、*Principles of Great Design*）。
> 适用范围：Ara 是 Windows 桌面原生 GUI（eframe/egui 0.29），不是网页。只取 HIG 的**原则与判断标准**，不套用 web 专属实现（backdrop-filter、spring 动画、Liquid Glass 材质）。已有规范见 `ui-guidelines.md`，本文是它的 HIG 依据与落地对照。

## 1. Eight principles（判断标准）

HIG 的八条原则不是教条，而是取舍工具。每条对应 Ara 的一条具体判断：

| 原则 | 含义 | 在 Ara 里的判断 |
|---|---|---|
| Purpose 目的 | 做有意义的事，先想清楚什么最重要 | 核心任务是「连上房间、传文件」；一切界面为此让路，不堆流程引导 |
| Agency 自主 | 让人按自己的方式操作，易恢复、可回头 | Enter 提交、Esc 取消、成员一键填 VIP；错误可重填，不锁死流程 |
| Responsibility 责任 | 以用户利益为先，透明、安全 | 验证文件/密码用途写清；切换房间前二次确认；不隐瞒连接失败原因 |
| Familiarity 熟悉 | 沿用已知概念，保持一致 | 页签 + 卡片 + 表单是桌面用户熟悉的模式；同一蓝色始终表示「当前/主操作」 |
| Flexibility 灵活 | 适配不同环境与能力 | 窗口可缩放（640×400 起）、键盘可达、指针精准操作、中文/超长文本不破版 |
| Simplicity 简单 | 清晰直接，去掉不必要的（≠极简） | 去掉与系统标题栏重复的标题；不写「第一步第二步」式蠢提示；控件靠近它所影响的内容 |
| Craft 匠心 | 每个细节都算数 | 对比度达标、圆角/间距成节奏、对齐、状态有文字+图标双重表达 |
| Delight 愉悦 | 是前七条的结果，不是装饰 | 靠「顺手、不打扰、反馈清楚」取悦，而不是动效和花哨 |

## 2. 平台：桌面（macOS/Windows 共用判断）

- 用户以**键盘 + 指针**为主，屏幕大、常多任务。→ 保留键盘提交/取消，控件命中区舒适，不依赖触控手势。
- 减少嵌套层级与模态依赖，维持合理信息密度。→ 四个页签平铺，单屏一类内容；模态仅「切换房间确认」一处。
- 尊重窗口可调整大小、全屏/多显示器。→ 内容用 `ScrollArea` 与弹性宽度，最小 640×400。
- 用系统提供的窗口外观，不做自定义窗口框。→ 沿用 eframe 原生窗口与标题栏。

## 3. 视觉规范

### 3.1 语义色（Color）
HIG：同一颜色不得表达不同含义；颜色必须在浅色/深色/高对比下都成立；信息不得只靠颜色传达。Ara 固定浅色画布，语义色集中在 `theme` 模块，禁止组件内写死。

| Token | 值 | 用途 |
|---|---|---|
| `ACCENT` | `#2882C8` | 当前页签、激活卡片、主按钮、卡片图标 |
| `ACCENT_SOFT` | `#E2EFFC` | 激活卡片的图标底、浅色强调 |
| `TEXT` | `#232830` | 主要文字 |
| `TEXT_MUTED` | `#6B7280` | 次要/说明文字（白底 ≈4.8:1，达标） |
| `SURFACE` | `#FFFFFF` | 卡片面 |
| `INPUT_BG` | `#F9FBFD` | 输入框底（比卡片略深，边界自然可辨） |
| `INPUT_BORDER` | `#C9D2DC` | 输入框描边 |
| `CANVAS` | `#F5F7FA` | 内容区底 |
| `BORDER` | `#E0E4EA` | 卡片描边 |
| `SUCCESS` | `#1E8755` | 已连接（配 ✓） |
| `WARNING` | `#B97D14` | 连接中（配 ◌） |
| `DANGER` | `#BE2D2D` | 失败/被踢（配 ✗） |
| `IDLE` | `#787878` | 未连接（配 ○） |

- 对比度底线 4.5:1（大字/非文本 3:1）。原说明色 `#828A94` 在白底仅约 3.3:1，本次调深为 `TEXT_MUTED`。
- 状态四态始终「颜色 + 符号 + 文字」三重表达，不依赖颜色单独传递。

### 3.2 字体排印（Typography）
HIG：用系统字体、建立层级、正文易读、支持字号变化。已有 `setup_fonts` 加载 `simhei.ttf` + 回退，符合「优先系统字体」。

| 层级 | 实现 | 用途 |
|---|---|---|
| 标题 | `ui.heading` | 卡片标题「连接设置」 |
| 强调 | `ui.strong` / `FontId(15)` | 操作卡标题、字段标签 |
| 正文 | 默认 14 | 输入、按钮、列表 |
| 说明 | `FontId(12)` + `TEXT_MUTED` | 卡片副标题、空态、hint |
| 数据 | `ui.monospace` | 人数、VIP、日志（防跳动） |

- 中文回退字体已注册到 Proportional 与 Monospace 两个 family；字号是相对点值，系统 DPI 缩放由 eframe 处理。
- 不写全大写、不堆装饰性文案。

### 3.3 布局与间距（Layout）
HIG 的 layout 不是"缩小窗口"，而是四条可执行原则：

1. **Order content by relative importance**（按重要性排序）：重要的放上/前。→ 大厅页三张操作卡在上，列表卡在下。
2. **Align elements / indentation conveys hierarchy**（对齐与缩进表达层级）：对齐让人认为相关，缩进表示从属。→ 表单用两列 Grid 对齐；列表项统一左对齐。
3. **Group related items**（用容器/留白/分隔线分组）：→ 每个功能块是一张白卡；"离线直连"折叠项也包进卡片，不裸露在灰底上。
4. **Adapt gracefully to window sizes**（优雅适配窗口尺寸，不留死空白）：这是上一轮做错的地方——**不要给中央面板套无限高的 `ScrollArea`**，它吃掉 `available_height`，使卡片只按内容高度绘制，下半屏出现割裂灰底。

具体结构：
- 顶部状态栏 → 页签栏 → 内容区，重要性递减。
- 内容区用 `Frame.inner_margin` 内嵌 10/8，不再整体滚动。
- 大厅：三张操作卡固定高 84；下方房间列表/成员卡用 `ui.available_height()` 算出剩余高度并**撑满**，卡内各自 `ScrollArea` 滚动。窗口缩放时卡片跟着长，无死空白。
- 传输：发送表单卡按内容高；成员卡撑满剩余。
- 日志：日志卡撑满剩余，内部 `ScrollArea::stick_to_bottom`。
- 连接：表单卡 + 离线直连卡各自按内容高（表单性质内容集中上部是合理的，不为填满而填满）。
- `section_card(title, min_height, content)`：`min_height=0` 表示按内容；传剩余高度则撑满，内部减去 header/margin 后 `set_min_height`。
- 间距用 4/8 节奏（4/6/8/10/12/16）；圆角卡片 12、操作卡 10。
- 默认窗口 840×460，最小 640×400；空列表时卡片内上部显示空态，下方留白是合理的（有数据时列表填满）。

## 4. 交互规范

- **按压态（Buttons）**：HIG 明确「自定义按钮必须有按压态」。自绘操作卡增加 `pressed` 态（更深填充 + 强调描边），点击有即时反馈。
- **反馈（Feedback）**：状态就近显示在顶部状态栏；错误同时进状态栏与日志；破坏性/不可逆操作（切换房间）才用模态确认，纯信息不打断。
- **模态（Alerts）**：模态只保留「切换房间」一处；标题直述处境，按钮用 1–2 词动词短语（「取消」/「切换并连接」），默认按钮在尾侧；Esc/取消明确可用。
- **键盘**：Enter 提交当前页主操作，Esc 关闭模态；提交期禁用主按钮并显示「连接中…」。
- **可恢复（Agency）**：退出房间、切换房间可逆（重新加入）；错误提示含原因与恢复动作，不写指责性文案。

## 5. 无障碍（Accessibility）

- 状态不靠单一通道：颜色 + 符号 + 文字。
- 交互控件有 hover 提示（`on_hover_text`），图标按钮有可访问名。
- 正文/说明文字对比度 ≥4.5:1。
- 键盘可达所有操作；窗口缩放不裁切内容。
- 暂不做：系统深色模式跟随（当前固定浅色，卡片为硬编码浅色，套深色会割裂——列为后续，非本次范围）。

## 6. HIG → Ara 落地对照

| HIG 条款 | 现状 | 本次处理 |
|---|---|---|
| Simplicity：去冗余 | 系统标题栏与状态栏都有「Ara」 | 删除状态栏重复标题 |
| Color：对比度 ≥4.5:1 | 说明色 `#828A94` 约 3.3:1 | 调深为 `#6B7280`，并集中为 token |
| Color：语义色统一管理 | 蓝色/状态色散落 8+ 处写死 | 提取 `theme` 常量，调用处替换 |
| Buttons：必须有按压态 | 操作卡只有 hover/active，无 pressed | 增加 pressed 态 |
| Layout：按重要性/分组/适配窗口 | 中央整体 ScrollArea 吃掉高度，卡片只按内容高，下半屏割裂灰底 | 去整体滚动；列表/成员/日志卡用 `available_height` 撑满，卡内各自滚动；高级项包进卡片成组 |
| Familiarity：控件可辨识 | 输入框边框极淡 | 增强输入框底色/边界对比 |
| Alerts：按钮动词短语 | 「确认切换」与标题重复 | 改为「切换并连接」 |
| Dark Mode：跟随系统 | 固定浅色 | 后续项，本次不做 |

## 7. 验收结果（2026-11-19）

- [x] `cargo clippy --workspace --all-targets -- -D warnings` 零警告；`cargo test --workspace` 全通过
- [x] `cargo build --release -p ara-gui` 通过；WSL `cargo test -p ara -p ara-server` 通过
- [x] 真机截图：大厅页（列表卡撑满、无死空白）、连接页（两卡成组）、传输页（表单对齐+成员卡撑满）通过；中文无乱码、无白屏、无错位裁切
- [x] 本机 `main.rs` md5 已同步 WSL 源码副本（见工作日志）
- [ ] 待用户确认：提交/推送、VPS 部署（本次仅改 GUI，未动服务端）

### 实现踩坑
- egui 0.29 浅色主题 `widgets.inactive.bg_stroke` 默认为 `Default`（宽度 0），输入框边框不可见；需自定义 Stroke。
- `ctx.set_visuals()` 单主题设置会被 eframe 的主题初始化覆盖，必须用 `ctx.set_visuals_of(Theme::Light/Dark, ...)` 分别设置才生效。
- `Color32::from_rgb` 是 `const fn`，语义色可做成 `const`；`Stroke::new` 宽度须显式写 `1.0_f32`，否则 `-D warnings` 下触发浮点回退报错。
- clippy `if_same_then_else`：按压态与激活态若颜色相同会被合并；按压态改用实心强调色与激活态浅色区分，同时强化按压反馈。
- **布局关键坑**：中央面板套 `ScrollArea::vertical()`（默认 max_size=∞）会让 `available_height` 失真，卡片只按内容高度绘制 → 下半屏死空白。去掉它，改由 `Frame.inner_margin` 内嵌，需要撑满的子卡用 `ui.available_height()` 算高度 + `ui.set_min_height()`，卡内再各自 `ScrollArea`。
- **egui 0.29 无 `Frame::min_size` / `auto_shrink` / `corner_radius`**（老版本 API），撑满只能靠 `set_min_height`；高度要扣掉 header(26)+inner_margin(12+14) 避免内容溢出。
- GUI 截图切页签坐标：窗口客户区物理坐标 y≈135（不是 176）；窗口左上 = `rect[0:2]`，页签 x 物理约 85/205/330/415。pyautogui 用屏幕绝对坐标 `(left+dx, top+135)` 才命中；PostMessage 的 y=176 落在命中区外。
