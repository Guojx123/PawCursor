# CLAUDE.md

PawCursor（爪爪光标）：跨平台 Rust 桌面宠物（macOS / Windows / Linux X11），代替鼠标箭头并跟随指针。上游为 `Mars-Sea/PawCursor`，当前仓库是 `Guojx123/PawCursor`（私有），在其上叠加了桌面玩耍模式、隐藏状态持久化、低功耗与快跟随优化。

## 代码地图

- `src/lib.rs`：平台无关核心（`cat`、`pose`、`morphology`、`figure`、`pet`、`render`、`signals`、`volume`），同时被 `wasm/` 和 `tests/` 使用。
- `src/main.rs` + `src/app.rs`：桌面端事件循环、帧调度、窗口/输入/设置编排；创建 panic/wake 代理。
- `src/tray.rs`、`src/settings.rs`、`src/update.rs`、`src/intro.rs`：托盘菜单、`settings.txt`、GitHub Releases 自动更新、开场动画。
- `src/render.rs` + `src/render/`：`gpu.rs` 为 wgpu 渲染；`soft_core.rs` 是 `figure.wgsl` 的 CPU 逐像素实现；`soft.rs` 是 Windows 7 的 `UpdateLayeredWindow` 呈现。`win7` 特性使用软件渲染且不需要 wgpu/DX12。
- `src/platform/mod.rs`：平台接口与跨平台 `wake()` 唤醒（macOS NSEvent 全局监听 / Windows Raw Input → `EventLoopProxy`，16ms 合并限流）；`macos.rs`、`windows.rs`（+ `windows/output.rs`）、`linux.rs` 各自实现 `Senses`、`over_menu`、`is_fullscreen`、`Arrow`、自启动等。
- `src/cat.rs`、`src/cat/motion.rs`、`src/cat/yarn.rs`：宠物行为、漫游（roam）、鼠标拎起拖拽（`carried`/`lift`）、跟随/冲刺、毛线球。
- `tests/motion.rs`、`tests/roam.rs` 等集成测试；`examples/pets/` 示例宠物。

## 常用命令

```sh
cargo test --locked                                        # 全量测试（macOS 上 116 项）
RUSTFLAGS="-D warnings" cargo check --all-targets --locked # 对应 CI 的 clippy -D warnings（本机无 clippy 时）
RUSTFLAGS="-D warnings" cargo +1.77.2 check --locked --all-targets --no-default-features --features win7 --target x86_64-pc-windows-msvc # Windows 7 兼容版（Rust 1.77.2）
RUSTFLAGS="-D warnings" cargo check --target x86_64-pc-windows-msvc --all-targets --locked
./scripts/package.sh --macos                               # 生成 dist/PawCursor.app 和 dist/PawCursor-macos-arm64.dmg
./scripts/package.sh                                       # macOS + Windows（Windows 需 mingw-w64 或 Docker）
./scripts/build-dmg.sh <PawCursor.app> <out.dmg>
```

打包产物输出到 `dist/`（已在 `.gitignore`）。macOS 本机只能构建 arm64 dmg；x86_64 dmg 和 Windows exe 由 GitHub Actions `.github/workflows/release.yml` 的 `workflow_dispatch` 或 `v*` tag 构建（Artifacts：`macos-release`、`windows-x86_64-release`、`windows-arm64-release`、`linux-*`）。

## 约定与红线

- CI（`ci.yml`）在 macOS / Windows / Linux 都跑 `cargo clippy --all-targets --locked -- -D warnings`：新增平台代码必须考虑非目标平台的 `dead_code`/`unused_imports`（用 `#[cfg(...)]` 门控），不要只在 macOS 上验证。
- 任何改动都必须保持三平台编译：共享代码优先放 `src/app.rs` / `src/cat*.rs`；平台相关逻辑放 `src/platform/` 并保持同名接口。
- 隐藏/退出/进入玩耍模式时系统箭头必须恢复（macOS `Arrow::show`；Windows `restore()` + guard 进程）；隐藏后宠物暂停、显示后原地继续。
- 网络仅存在于 `src/update.rs`：只允许 `https://github.com/Guojx123/PawCursor/` 前缀；每日最多自动检查一次（`settings.txt` 的 `last_update_check`）；下载必须通过 `SHA256SUMS.txt` 校验，缺失即拒绝安装。**更新源硬编码为 `Guojx123/PawCursor` 仓库**，改发布地址时需同步修改 `RELEASE_API`/`RELEASES_PAGE` 和 `is_allowed_release_url`。
- 宠物是纯数据 `pet.toml`，不执行代码；`settings.txt` 字段保持向后兼容（读取未知/缺失字段用默认值）。
- 低功耗约束：空闲 15fps / 过渡 30fps / 入睡 8fps；WindowServer/LaunchServices/光标 TIFF 查询已降频或事件驱动，不要恢复成每 tick 全量轮询；macOS/Windows 入睡时靠 `wake()` 即时唤醒（Linux 保持 30Hz 轮询）。
- 平台设置路径：macOS `~/Library/Application Support/Cat Cursor/`、Windows `%APPDATA%\Cat Cursor\`、Linux `~/.local/share/pawcursor/`。
- 文档语言为中文；`README.md` 是面向用户的主文档，`skills/cat-cursor-pet/SKILL.md` 是宠物格式说明与 AI 提示词（`web/public/` 下有同步副本）。
- 本仓库推送：`origin` 为 `https://github.com/Guojx123/PawCursor.git`（私有仓库），HTTPS 推送使用系统凭证管理器里的 GitHub token（本机 SSH key 是 `nanchang-travel` 的 deploy key，不能推此仓库）。
