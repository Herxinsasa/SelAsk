<div align="center">

<img src="projects/selask/src-tauri/icons/icon.png" width="88" height="88" alt="SelAsk Logo" />

# SelAsk

**轻量级 Windows 10 / 11 划词 AI 助手 & 像素桌面宠物**

`Tauri v2` · `Rust` · `React 19` · `TypeScript` · `Windows DPAPI` · `Obsidian Ready`

</div>

**SelAsk** 是一款面向 Windows 10 / 11 的轻量级划词 AI 桌宠工具：左键拖选文字松开即出柔和极简操作条，支持翻译、解释、总结、多轮追问、网页搜索与 Markdown 按天归档（直连 Obsidian），并在桌面常驻一只可拖拽贴边、会随状态换表情、可自定义导入的像素小宠物。

---

## 图标与多主题视觉

应用采用圆角方形徽标（柔和蓝 `S` 与星芒点缀），**托盘图标与各窗口图标会随主题实时切换**；同时支持第 4 档 **跟随系统（System）**，自动感知 Windows 深浅色设置。

| <img src="projects/selask/src-tauri/icons/icon-light.png" width="64" height="64" alt="暖白主题图标" /> | <img src="projects/selask/src-tauri/icons/icon-white.png" width="64" height="64" alt="纯白主题图标" /> | <img src="projects/selask/src-tauri/icons/icon-dark.png" width="64" height="64" alt="暗夜主题图标" /> |
| :---: | :---: | :---: |
| **暖白（Light · 默认）** | **纯白（White）** | **暗夜（Dark）** |
| 柔和米白纸感，久看不刺眼 | 极简清爽纯白，贴合现代桌面 | 低对比深灰夜读，夜间护眼 |

---

## 像素桌面宠物特色

### 内置 6 套 16×16 像素宠物

全部使用精修 16×16 点阵与高清 `nearest-neighbor` 缩放渲染，无模糊锯齿；支持鼠标左键拖拽自动贴合屏幕左右边缘，点击桌宠即可快速呼出菜单或打开设置抽屉。

| 预览 | 名称与代号 | 造型与风格特色 |
| :---: | :--- | :--- |
| <img src="docs/assets/pets/octo.png" width="56" height="56" alt="Octo-Buddy" /> | **像素小章鱼**（`Octo-Buddy` · 默认） | 柔珊瑚粉圆脑袋 + 四条小触手，思考冒蓝点，开心举触手冒星 |
| <img src="docs/assets/pets/ghost.png" width="56" height="56" alt="Ghost-Buddy" /> | **像素小幽灵**（`Ghost-Buddy`） | 经典圆顶波浪下摆轮廓，呆萌轻盈，思考亮蓝星，开心冒粉腮红 |
| <img src="docs/assets/pets/mug.png" width="56" height="56" alt="Mug-Buddy" /> | **像素小咖啡杯**（`Mug-Buddy`） | 书桌学习标配：奶白咖啡杯 + 侧面把手 + 袅袅热气，暂停变冷杯打盹 |
| <img src="docs/assets/pets/tv.png" width="56" height="56" alt="TV-Buddy" /> | **极简迷你小电视**（`TV-Buddy`） | 统一奶白机身 + 深靛蓝屏幕，纯粹用清晰像素颜文字表情反馈状态 |
| <img src="docs/assets/pets/cloud.png" width="56" height="56" alt="Cloud-Buddy" /> | **像素小云朵**（`Cloud-Buddy`） | 蓬松轻盈不挡视野，开心冒星光，接口异常时变成带闪电小乌云 |
| <img src="docs/assets/pets/memo.png" width="56" height="56" alt="Memo-Lamp" /> | **像素小台灯**（`Memo-Lamp`） | 书桌小台灯造型，AI 思考时灯罩点亮暖光，归档成功冒出薄荷星 |

### 6 态实时反馈与自定义宠物包

以默认的 **像素小章鱼（Octo-Buddy）** 为例，桌宠会依据当前操作实时切换表情与光效：

| <img src="docs/assets/pets/octo-idle.png" width="48" height="48" alt="idle" /> | <img src="docs/assets/pets/octo-hover.png" width="48" height="48" alt="hover" /> | <img src="docs/assets/pets/octo-thinking.png" width="48" height="48" alt="thinking" /> | <img src="docs/assets/pets/octo-happy.png" width="48" height="48" alt="happy" /> | <img src="docs/assets/pets/octo-sleep.png" width="48" height="48" alt="sleep" /> | <img src="docs/assets/pets/octo-error.png" width="48" height="48" alt="error" /> |
| :---: | :---: | :---: | :---: | :---: | :---: |
| **待机** (`idle`) | **悬停** (`hover`) | **思考** (`thinking`) | **开心** (`happy`) | **休眠** (`sleep`) | **异常** (`error`) |

- **悬停换图 + 柔和背发光**：鼠标移到桌宠上即自动切换专属悬停帧，并亮起柔和高亮光晕（无生硬矩形背景框）。
- **桌面工作区边界限位 + 贴宠自定义菜单**：拖拽桌宠时实时限制在屏幕工作区内（绝不拖入任务栏或拖出桌面，兼容多屏切换）；点击或右键桌宠弹出跟随主题的自定义浮层菜单（显式手形光标与柔和主题色/警示色悬浮高亮），与设置抽屉统一紧贴宠物主体 `6px` 展开。
- **无打扰交互**：拖动桌宠或点击窗口外桌面/任务栏/其他软件时，设置抽屉自动隐藏（打开系统文件选择窗期间保持安全豁免）；支持通过设置抽屉标题栏自由手动拖动。
- **自定义宠物扩展**：设置页支持一键 **导出模板与制作规范**（含 `pet.json` 清单 + 6 态示例 SVG +《宠物包制作规范.md》），也支持直接导入个人绘制的 `PNG / SVG / WebP` 多帧宠物包，经受控 `selask-pet://` 协议安全加载。

---

## 核心特性

<div align="center">
  <img src="docs/assets/action-bar.png" width="760" alt="SelAsk 划词工作条效果与一键屏蔽菜单" />
  <br />
  <sub>左键拖选即出工作条（暖白主题）；点击最右侧 <code>×</code> 可直接仅本次隐藏、在当前应用永久禁用或暂停全局划词（暗夜主题）</sub>
</div>

<br />

- **零组合键左键划词**：左键拖选文本松开即出操作条，无需按 Ctrl/Alt 等修饰键；采用 Windows UI Automation 优先取词 + 剪贴板无损回退，并内置 **打字防误触冷却、文件对话框/地址栏防误触、密码框过滤、自身窗口隔离**；点击工作条最右侧 `×` 可一键选择「仅本次隐藏 / 在当前应用禁用 / 暂停全局划词」，设置黑名单也支持直接「从运行中应用选择」。
- **多协议自定义 AI**：同时支持 **OpenAI 兼容** 与 **Anthropic 原生 Messages API**；支持在线拉取模型列表、一键测活、思考深度（关闭/自动/低/中/高）与回复风格预设；支持设置全局默认模型与单动作独立绑定；**API Key 使用 Windows DPAPI 本机加密存储**，不经过任何第三方中转。
- **Obsidian 友好 Markdown 归档**：支持自定义归档目录、文件名前缀与当日追加文件名实时预览（`YYYY-MM-DD.md`）、3 套中性预设及本地 `.md` 模板导入；AI 回复气泡支持多轮追问、输入法组字回车防误发、未保存「个人感悟」三选一防误关保护，以及淡绿/淡红/淡琥珀/淡靛蓝 4 态无关闭按钮轻提示。
- **双形态交付与灵活数据目录**：
  - **安装版 `SelAsk.exe`**：NSIS 安装包与卸载程序均配备专属图标及向导配图，支持简体中文 / English；默认数据位于 `%APPDATA%\SelAsk`，亦可在「通用 → 数据与目录」一键更改并自动迁移至任意盘符目录；
  - **便携免安装版 `SelAsk-portable.zip`**：内含 `SelAsk.exe` 与 `portable` 标记文件，所有配置、历史、自定义宠物与 WebView2 缓存均留在同级 `data/` 目录，不污染宿主机环境。

---

## 仓库结构

- `projects/selask/`：Tauri v2 + Rust 后端与 React 19 + TypeScript 前端源码、图标资源及便携打包脚本（[pack-portable.ps1](projects/selask/scripts/pack-portable.ps1)）
- `docs/`：基线架构规范、视觉与交互规范、内置像素宠物预览资源（[docs/assets/pets/](docs/assets/pets)）及 `ITER-001` 迭代设计/验证文档

## 本地构建与打包（Windows 10 / 11）

```powershell
cd projects/selask
pnpm install
pnpm tauri build --bundles nsis
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/pack-portable.ps1
```
