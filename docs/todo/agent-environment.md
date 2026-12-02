# Agent 环境注入待办

目标是从不同项目打开 Agent 会话时，让其工具命令直接使用项目选定的 Java。`cart exec` 提供按命令注入的通用入口，自动注入可以按平台逐步接入。

## Codex 共享后台

- 在 Windows 上用 Codex CLI 0.172.0 验证过，同一个共享后台可同时为两个不同项目的临时会话应用独立的 `shell_environment_policy.set`。本机假模型触发了真实工具调用，两个会话分别读到了 Java 21 和 Java 25 的 `JAVA_HOME`、`JDK_HOME` 和 `java.exe`。这次走的是 App Server 创建会话接口，交互式 CLI 的 `-c` 端到端验证仍待补齐。
- CLI 接入时只传 `shell_environment_policy.set` 的所需键，沿用 Codex 默认或用户配置的 `inherit` 和环境过滤规则。`PATH` 是整条覆盖，待验证如何取得共享后台实际使用的 `PATH`，再将项目 JDK 的 `bin` 加到最前并保留现有工具路径。
- 已加载会话的 `resume`、运行中切换工作目录，以及默认加载 profile 时 Java 变量是否会被再覆盖，需要分别验证。用户直接执行 shell 命令的入口曾出现 profile 覆盖 Java 环境。`codex --no-daemon` 可用于临时继承启动 shell 的环境。

[Codex 环境策略](https://developers.openai.com/codex/config-advanced#shell-environment-policy) · [Codex 0.172.0 客户端转发源码](https://github.com/openai/codex/blob/rust-v0.172.0/codex-rs/tui/src/app_server_session.rs#L2570-L2603)

## Codex 本地 MCP

- 在 Windows 上用 Codex CLI 0.172.0 验证过，`shell_environment_policy.inherit = "all"` 和 `.set` 作用于 Codex 执行的 Shell 命令。本地 stdio MCP 使用自己的环境变量名单，默认不传递 `CART_INSTALL_ROOT`。Context7 通过 `cart exec node@26 -- npx.cmd` 启动时，Cart 因为读不到工具目录而退出，Codex 随后报告握手连接关闭。临时给 Context7 显式设置 `env.CART_INSTALL_ROOT`，或在 Codex 进程已有该变量时配置 `env_vars = ["CART_INSTALL_ROOT"]`，均已验证能完成握手并列出工具。
- 接入 Codex 时，验证 PowerShell 当前会话中的变量能否传给新启动和已运行的 Codex 共享后台，并以 `codex --no-daemon` 作对照。再单独验证本地 stdio MCP 实际收到哪些变量，尤其是 `CART_INSTALL_ROOT` 和 `PATH`，确认是否有受支持的方式在不同项目会话中传递各自的值。

[Codex MCP 配置](https://developers.openai.com/codex/mcp#stdio-servers) · [Codex 0.172.0 MCP 环境变量源码](https://github.com/openai/codex/blob/rust-v0.172.0/codex-rs/rmcp-client/src/utils.rs#L16-L26)

## 安装和后续配置

- 安装器提供可选的 Agent 终端环境注入，首个选项为 Codex。用可直接运行的 `codex --version` 检测可用性，检测失败时置灰。通过绝对路径启动的 Codex 安装不在检测范围内。
- 用户勾选后，在 PowerShell Profile 写入 Cart 管理的 `codex` 函数。函数调用原版 CLI，只在已验证支持的本地交互入口注入环境，其他调用原样转发。复用现有 Profile 写入逻辑，保留用户内容、编码和换行，支持重装、禁用和卸载时移除该托管块。
- 增加 Cart CLI 的交互式 Agent 配置入口，允许先安装 Cart，再安装 Agent CLI。入口列出支持的 Agent、当前可用性及启用状态，允许启用或禁用对应的 Profile 集成。命令名称待定。

## 其他 Agent 与兜底

- Claude Code 的 `CLAUDE_ENV_FILE` 支持 Bash 会话注入。Windows PowerShell 对包含路径分隔符的变量值有限制，接入前需验证启动继承。[Claude Code Hooks](https://code.claude.com/docs/en/hooks#persist-environment-variables)
- Gemini CLI 可加载项目 `.env`，也能用 `BeforeTool` 改写 shell 调用。Cursor 的 `preToolUse` 可更新 Shell 输入，需实测 CLI。Copilot CLI 的 hook `env` 作用于 hook 进程，OpenCode 则需按实际版本核对 shell 插件接口。[Gemini CLI Hooks](https://geminicli.com/docs/hooks/reference/#beforetool) · [Cursor Hooks](https://cursor.com/docs/hooks) · [Copilot CLI Hooks](https://docs.github.com/en/copilot/reference/hooks-reference)
- 安装器提供 Java shim。Agent 的 `PATH` 命中它时，`java` 会使用当前项目配置，无配置时会提示 `cart use` 和显式版本的 `cart exec`。如果 Agent 优先找到其他 Java，或 Wrapper 通过 `JAVA_HOME` 启动 Java，用 `cart exec` 包住原命令以应用 Cart 的项目环境。
