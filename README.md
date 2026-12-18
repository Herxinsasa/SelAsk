# SelAsk — 轻量级 Windows 划词 AI 助手 & 像素桌面宠物

**SelAsk** 是一款面向 Windows 10 / 11 的轻量级划词 AI 桌宠工具：左键拖选文字即弹出柔和极简操作条，支持翻译、解释、总结、多轮追问、浏览器搜索、Markdown 按天本地归档（兼容 Obsidian），并配备可拖拽贴边与自定义导入的像素桌面宠物。

## 核心特性

- **零组合键划词**：左键拖选松开即出，内置防误触过滤（自身窗口隔离、标题栏/边框忽略、修饰键排除、进程黑名单）及剪贴板无损回退。
- **多协议自定义 AI**：支持 **OpenAI 兼容** 与 **Anthropic 原生 Messages API**，支持在线获取模型列表、思考深度调节与回复风格预设；**API Key 使用 Windows DPAPI 本机加密存储**，不经过任何第三方中转。
- **Markdown 按天归档**：支持自定义归档目录、模板预设与 `.md` 模板导入，标准纯文本追加写入，可直接接入 Obsidian 等本地知识库。
- **像素桌面宠物与多主题**：内置 6 套 16×16 像素宠物并支持导入自定义 5 态宠物包；支持暖白 / 纯白 / 暗夜 / 跟随系统 4 档主题，托盘与窗口图标随主题实时变色。
- **双模式交付**：支持 **NSIS 安装版** 与 **便携免安装版**（同目录放置 `portable` 标记文件即可将全部配置与 WebView2 缓存留在 `data/`）。

## 技术栈

- **桌面宿主与底层**：Tauri v2 · Rust · Windows UI Automation · Win32 Hook / DPAPI
- **前端界面**：React 19 · TypeScript · Zustand · Lucide SVG

## 仓库结构

- `projects/selask/`：Tauri v2 + Rust 后端与 React 19 + TypeScript 前端源码及打包脚本（[pack-portable.ps1](projects/selask/scripts/pack-portable.ps1)）
- `docs/`：基线架构规范、视觉与交互规范及 `ITER-001` 迭代设计与验证文档

## 本地构建与打包（Windows 10 / 11）

```powershell
cd projects/selask
pnpm install
pnpm tauri build --bundles nsis
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/pack-portable.ps1
```
