# Forward in Tray

一个面向 Windows 和 macOS 的轻量 SSH 本地端口转发工具。程序常驻系统托盘，一组 SSH 凭据可以管理多条端口映射。

## 功能

- 中文设置界面，用户名默认值为 `root`，SSH 端口默认值为 `22`。
- 第一条本地端口和远程端口均使用真实默认值 `5173`，不是 placeholder。
- 支持动态添加、删除多条 `127.0.0.1:本地端口 -> SSH -> 127.0.0.1:远程端口` 映射。
- “测试并保存”会校验输入、检查本地端口、测试 SSH 密码认证，并实际打开每个远端 TCP 通道。
- 全部检查通过后，使用 AES-256-GCM 加密配置，再停止旧隧道并切换到新配置。
- 配置有效时，后续启动只显示托盘图标并自动连接，不主动显示设置窗口。
- 程序启动连接成功或“测试并保存”成功后，使用默认浏览器打开第一条映射的本地网址。
- SSH 断开后在托盘显示中文错误，并使用最长 60 秒的指数退避自动重连。
- 托盘提供状态、按本地端口展开的“打开网页”子菜单、“设置”和“退出”。
- Windows release 构建不显示控制台窗口；设置窗口可通过 Alt+Tab 选择。
- macOS 显示设置时使用普通应用激活策略，可通过 Cmd+Tab 选择；隐藏时切换为仅托盘模式。
- 单实例运行，重复启动会唤起现有实例的设置窗口。

## 技术栈

- Tauri 2：原生窗口、系统托盘和跨平台打包
- Vanilla TypeScript + Vite：轻量设置界面
- Rust + Tokio + russh：SSH 密码认证、通道和多端口转发
- AES-256-GCM：带完整性认证的配置加密

## 开发环境

需要安装：

- Node.js 20 或更新版本
- Rust stable
- Tauri 2 对应的 Windows 或 macOS 系统依赖

安装依赖并启动：

```bash
npm install
npm run tauri dev
```

只运行前端检查：

```bash
npm run check
npm run build
```

运行 Rust 检查：

```bash
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

## 构建安装包

Makefile 会根据当前操作系统构建对应的桌面程序和安装包：

```bash
make build
```

也可以显式选择目标：

```bash
make build-macos
make build-windows
```

也可以指定 CPU 架构：

```bash
make build-macos-x64
make build-macos-arm64
make build-windows-x64
make build-windows-arm64
```

macOS 目标生成 `.app` 和 `.dmg`，Windows 目标生成 NSIS `.exe` 安装器。Tauri 的桌面打包依赖系统原生工具链，因此 `build-macos*` 必须在 macOS 运行，`build-windows*` 必须在 Windows 运行。在 macOS 执行 `make build-windows` 会直接提示使用 Windows 或 GitHub Actions，不会尝试把 Windows bundle 交给 macOS 版 Tauri CLI。

架构目标要求 Rust 已安装对应 target。例如：

```bash
rustup target add aarch64-apple-darwin
rustup target add x86_64-pc-windows-msvc
```

不使用 Make 时，可以直接运行：

```bash
npm run tauri build
```

构建结果位于 `src-tauri/target/release/bundle/`。仓库未配置开发者证书、Windows 签名或 Apple 公证，因此发布构件会触发系统的未签名应用警告。

## 发布

GitHub Actions 会为每次提交构建以下四组 artifact：

- macOS x64
- macOS ARM64（Apple Silicon）
- Windows x64
- Windows ARM64

推送 `v*` 格式的 tag 会在四组构建全部成功后创建 GitHub Release，并上传 `.dmg` 和 NSIS `.exe` 安装包：

```bash
git tag v0.1.0
git push origin v0.1.0
```

发布前应确保 tag 版本与 `package.json`、`src-tauri/Cargo.toml` 和 `src-tauri/tauri.conf.json` 中的版本一致。当前 release 构件未签名，也未做 Apple 公证。

## 配置存储

配置保存在 Tauri 应用配置目录的 `config.enc` 中：

- macOS：通常位于 `~/Library/Application Support/io.github.cyvadra.forward-in-tray/`
- Windows：通常位于 `%APPDATA%\io.github.cyvadra.forward-in-tray\`

完整配置使用 AES-256-GCM 加密。密钥由代码中的固定 secret 经 SHA-256 派生，每次保存生成新的随机 nonce。密文被篡改、nonce 无效或解密失败时，程序会把配置视为无效。

## 安全限制

本工具只把本地端口绑定到 `127.0.0.1`，不会主动向局域网暴露服务。

按当前产品决定，SSH 客户端会始终接受服务端主机密钥。这意味着程序**不能防御 SSH 中间人攻击**。不要在不可信网络中把它用于高价值凭据或敏感流量。

硬编码 secret 只能防止配置文件直接以明文暴露。能够读取或逆向应用程序的本机攻击者可以恢复密钥，因此它不能替代 Windows Credential Manager 或 macOS Keychain。

当前仅支持密码认证，不支持 SSH 私钥、ssh-agent、跳板机或自定义远端目标主机。

## 项目结构

```text
src/                    中文设置界面与 Tauri IPC
src-tauri/src/config.rs 配置模型、校验和 AES-256-GCM 存储
src-tauri/src/ssh.rs    SSH 连接、认证和 direct-tcpip 通道
src-tauri/src/tunnel.rs 多本地监听器和双向转发
src-tauri/src/controller.rs 保存事务、状态和自动重连
src-tauri/src/tray.rs   动态托盘菜单
src-tauri/src/window.rs Windows/macOS 窗口生命周期
```