# SelAsk

轻量级 Windows 10/11 全局划词 AI 桌宠助手（Tauri v2 + Rust + React/TypeScript）。

## 核心特性
- 左键拖选松开直出动作条（无需组合键盘，UIA 优先 + 剪贴板快照回退，含黑名单与多重防误触）
- 单一交互气泡支持流式翻译/解释/总结、多轮追问（OpenAI 兼容 + Anthropic 原生协议）与直归档注解/个人感悟
- 按天本地 Markdown 追加归档（自定义路径与模板，不强绑定 Obsidian）+ 500 条本地历史快照索引
- 常驻桌面像素小宠物（6 套内置高辨识角色 + 自定义 `pet.json` 素材包导入），全界面采用 Lucide 矢量 SVG 零 Emoji 依赖
- 支持便携免安装目录（`portable` 标记隔离数据与 WebView2 缓存）与 NSIS 安装包双交付、DPAPI 本机密钥加密、开机自启与单实例唤醒

## 开发与构建命令
```powershell
pnpm install
pnpm typecheck
pnpm test
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tauri dev
pnpm tauri build
powershell -File scripts/pack-portable.ps1
```
