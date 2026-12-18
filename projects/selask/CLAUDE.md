# SelAsk 子工程 AI 入口

- **定位**：Windows 10/11 轻量划词 AI 桌宠桌面应用（Tauri v2 + Rust + React/TS）。
- **架构权威**：[技术架构.md](../../docs/01-baseline/技术架构.md)、[设计规范.md](../../docs/01-baseline/设计规范.md)、[需求设计.md](../../docs/02-iterations/v0.1/ITER-001-selask-mvp/需求设计.md)、[接口契约.md](../../docs/02-iterations/v0.1/ITER-001-selask-mvp/接口契约.md)。
- **编码与格式**：全仓 UTF-8 无 BOM + LF 行尾 + 末尾换行；Rust `snake_case`，React 组件 `PascalCase`，TS 工具/Store `camelCase`；公共 API 附文档注释；严禁在日志或错误详情中打印明文 API Key。
- **日志格式**：单行 `{YYYY-MM-DD HH:MM:SS.mmm} | [{module}] {LEVEL} {fn} {line} {english_lowercase_msg}`，末尾不加句点，使用 `src-tauri/src/logging.rs` 统一宏。
- **核心约束**：
  - `tauri-plugin-single-instance` 必须在 `tauri::Builder` 首位注册；
  - `WH_MOUSE_LL`/`WH_KEYBOARD_LL` 回调严格 `< 1ms`，禁止调 COM/UIA/Sleep/剪贴板；
  - `overlay` 窗口四态严格复位 `WS_EX_NOACTIVATE`/`WS_EX_TRANSPARENT`；
  - 全 UI 严禁依赖系统 Unicode Emoji 字体，统一使用 `lucide-react` SVG；外部导入 SVG 仅允许经 `<img>` 渲染。
- **常用命令**：`pnpm typecheck` / `pnpm test` / `pnpm build` / `cargo check --manifest-path src-tauri/Cargo.toml` / `cargo test --manifest-path src-tauri/Cargo.toml` / `pnpm tauri build`。
