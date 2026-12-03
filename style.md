# Designing for Windows

Apple Human Interface Guidelines 的 Windows 桌面设计总纲 · 2026-11-21

从用户的任务出发，决定窗口承载什么、操作在哪里发生，以及软件怎样把结果交代清楚。下文从 HIG 提炼判断原则，并以 Windows 的窗口、输入和辅助功能约定解释其在桌面上的用法。

## 一、阅读范围与平台取舍

从 Apple 官方 HIG 的 DocC 主题目录递归展开，并核对同一 HIG 文集内的文章引用。本次取得 **1 个首页和 172 个去重子页面**。下面的计数包含各栏的目录页；外链的开发 API、视频和第三方网页不属于这棵内容树。[HIG 首页](https://developer.apple.com/design/human-interface-guidelines/) · [官方结构化目录](https://developer.apple.com/tutorials/data/design/human-interface-guidelines.json)

| 主题 | 页数 | 对 Windows 设计的启发与边界 |
| --- | ---: | --- |
| [Getting started](https://developer.apple.com/design/human-interface-guidelines/getting-started) | 10 | macOS 的可调整窗口、并行任务与桌面最接近。手表的快速扫读适合后台状态；电视的远距焦点、空间界面的深度和游戏沉浸感各有设备前提。桌面产品应按实际观看距离和输入设备调整信息密度。 |
| [Foundations](https://developer.apple.com/design/human-interface-guidelines/foundations) | 19 | 排版、布局、颜色、写作、包容与隐私共同决定信息是否可读。图标采用 Windows 熟悉的图形；材质只在需要区分层级时使用，同时提供纯色表面。 |
| [Patterns](https://developer.apple.com/design/human-interface-guidelines/patterns) | 26 | 将启动、输入、加载、反馈、文件操作、中断和恢复连成完整任务。打印、影音播放、健身等模式只在产品真正提供对应任务时引入。 |
| [Components](https://developer.apple.com/design/human-interface-guidelines/components) | 73 | 根据意图选择列表、命令、导航、进度与确认。Dock、菜单栏及小组件展示了“把命令放到使用场景”的原则；在 Windows 落为窗口、任务栏、通知区域和文件选择器。 |
| [Inputs](https://developer.apple.com/design/human-interface-guidelines/inputs) | 14 | 区分焦点、选择与执行。键盘、鼠标和触控均应能完成主任务。数码表冠、眼动、遥控器和笔的专属动作说明了输入设备的差异；关键动作始终提供可见入口。 |
| [Technologies](https://developer.apple.com/design/human-interface-guidelines/technologies) | 30 | VoiceOver 的语义标注在 Windows 对应 UI Automation 与 Narrator。跨设备协作、共享、身份和支付类文章共同提示要说清对象、范围与授权。平台服务、健康数据或支付能力均需实际产品需求。 |

## 二、Windows 桌面设计准则

### 1. 先决定窗口服务的任务，再决定导航

主窗口承载持续工作。稳定的一级导航使用目的地名称；「刷新」「复制」「重试」紧邻受影响的对象。子页面应有标题和明确返回目标，返回后恢复先前选中行与滚动位置。异步更新保持用户当时的阅读位置。只有用户主动启动且预期前进的流程，才可在成功后自动进入下一步。[Apple · Layout](https://developer.apple.com/design/human-interface-guidelines/layout) · [Apple · Focus and selection](https://developer.apple.com/design/human-interface-guidelines/focus-and-selection) · [Microsoft · Navigation](https://learn.microsoft.com/en-us/windows/apps/design/basics/navigation-basics)

保留系统标题栏、贴靠、最小化、最大化和 Alt+F4。普通最小化进入任务栏；「在后台继续」可明确送入通知区域，并提供恢复窗口与退出入口。窗口重新激活时恢复用户的目标、文件与焦点。一个辅助窗口只解决一个必须当场决定的问题，正文可以滚动，决定按钮应持续可达。[Apple · Windows](https://developer.apple.com/design/human-interface-guidelines/windows) · [Apple · Multitasking](https://developer.apple.com/design/human-interface-guidelines/multitasking) · [Microsoft · Dialogs](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/dialogs-and-flyouts/dialogs)

### 2. 空间先给可识别的内容，再给装饰

用标题、对齐、行距表达分组。连续列表使用共享列与轻分隔线。卡片适合需要单独操作的一组内容；把一块空区域扩成整屏卡片会让真正的数据显得次要。工作区变窄时先折叠辅助详情，再将并排字段上下排列，最后让正文纵向滚动。断点取决于标签、值和必要操作能否同时容纳。跨显示器或改缩放时，重新计算可用逻辑宽度与文字测量值。[Apple · Lists and tables](https://developer.apple.com/design/human-interface-guidelines/lists-and-tables) · [Microsoft · Responsive design](https://learn.microsoft.com/en-us/windows/apps/design/layout/responsive-design)

用字号和字重区分页面标题、正文与辅助说明。让控件高度跟随系统文字大小，给中文、重音字符与多行文本留足空间。优先使用 Windows 界面字体与对应语言的字体回退；需要纵向对齐、逐位比较的数值可用等宽数字。[Apple · Typography](https://developer.apple.com/design/human-interface-guidelines/typography) · [Microsoft · Typography](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/typography)

### 3. 为系统外观、键盘和读屏共同设计

定义窗口底色、内容面、正文、次要文字、选中背景与前景、键盘焦点和错误等语义色。浅色、深色分别取值；在 Windows 对比度主题下，让前景与背景成对取系统颜色。选中要有持续的形状或指示线，焦点另画清晰轮廓。状态同时提供可读文字。检查用户能否在对比度主题下区分选中、焦点、禁用与错误。[Apple · Color](https://developer.apple.com/design/human-interface-guidelines/color) · [Apple · Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility) · [Microsoft · Contrast themes](https://learn.microsoft.com/en-us/windows/apps/design/accessibility/high-contrast-themes)

Tab / Shift+Tab 跨操作组，方向键在列表中移动，Enter 执行获得焦点的操作，Esc 只关闭最上层交互。触控、右键、拖放和悬停信息都要有键盘可达的等价入口。重要控件暴露名称、角色、值、选中及禁用状态；有多行「复制」时，辅助名称带上对象。弹窗打开时限制焦点范围，关闭后返回触发点，触发点消失则返回列表。用 Narrator 实际完成任务才能验证播报顺序。[Apple · Keyboards](https://developer.apple.com/design/human-interface-guidelines/keyboards) · [Apple · VoiceOver](https://developer.apple.com/design/human-interface-guidelines/voiceover) · [Microsoft · Keyboard interactions](https://learn.microsoft.com/en-us/windows/apps/develop/input/keyboard-interactions)

### 4. 用户看到的结果必须有相应证据

按下控件后立即反馈。持续时间未知时说明当前阶段，只有可测量的任务才显示百分比。完成反馈应对应用户的目标：例如，文档写入磁盘后才显示「已保存」。发生错误时，在相关对象旁说明影响并给出恢复入口，保留用户已输入的内容。[Apple · Feedback](https://developer.apple.com/design/human-interface-guidelines/feedback) · [Apple · Progress indicators](https://developer.apple.com/design/human-interface-guidelines/progress-indicators)

动效用于解释对象之间的关系或状态变化。允许用户中途反向操作；系统启用减少动画时直接呈现终态。焦点移动、取消和确认应即时生效。[Apple · Motion](https://developer.apple.com/design/human-interface-guidelines/motion)

### 5. 在做决定的地方解释代价

用具体动词说明决定的后果。权限说明应在用户能理解用途、且仍可选择的时候出现：若授权是主要任务的前提，可以在启动时说明；若仅个别功能需要，可在选择该功能时说明。给出拒绝后的可用范围与稍后授权的入口。敏感字段默认遮蔽，后台通知尊重用户的打扰设置和锁屏隐私。[Apple · Privacy](https://developer.apple.com/design/human-interface-guidelines/privacy) · [Apple · Modality](https://developer.apple.com/design/human-interface-guidelines/modality) · [Apple · Managing notifications](https://developer.apple.com/design/human-interface-guidelines/managing-notifications)
