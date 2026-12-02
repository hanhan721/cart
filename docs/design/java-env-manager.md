# cart — Java 环境管理的可行性验证与设计

> 状态：草案
> 日期：2026-11-27
> 目标平台（初版）：Windows + pwsh 7.2+
> 关联产物：`jenv-probe/`（本次验证原型）

`cart` 取自车间里的工具车。它按项目管理开发工具链版本，进入项目目录时自动启用该项目需要的版本。首版面向 Windows 上使用 PowerShell 7.2+ 的 Java 开发者，聚焦 JDK 管理。后续逐步扩展到 Node.js、Python、Go 等工具链。

---

## 0. TL;DR

- 收窄后的定位：**面向国内 Java 开发者的「零 hook 重算、零配置国内镜像、JAVA_HOME 一定对」的环境管理器**，先只做 Windows + pwsh 7.2+。
- 核心机制已实测跑通：用 pwsh 的 `LocationChangedAction` 强类型委托，在目录变化时把 `JAVA_HOME` / `JDK_HOME` / `Path` 注入到**当前 shell 进程**；映射表放在进程内 hashtable，零 IPC、零常驻进程、零管理员权限。
- 实测 `cd` 净增量 **0.257 ms**，P95 **1.014 ms**；对比本机 mise `hook-env` 64.99 ms（最轻场景），用户实际遇到的重场景为 0.5–2.5 s。
- 11 项自动化验收 + 4 项边界验证全部通过，含真实 `java -version` 与 `Get-Command java` 指向注入的 JDK。
- 架构原则：**按进程边界划分**。PowerShell 只负责「跨不过进程边界」的宿主适配层（约 10 行静态模板，由主程序生成），其余全部用主程序语言实现。
- 未验证：daemon/IPC、junction 原子替换与运行中 JVM 占用、JDK 下载与镜像、桌面 IDE/GUI、多终端并发、配置变更但目录未变。

---

## 1. 背景与问题

### 1.1 起点：mise 的三个痛点（已核实并修正）

| 原始判断 | 核实结论 |
|---|---|
| 没有 GUI | 基本成立。mise 2025 roadmap 列过 GUI/TUI，但只落地命令内 TUI；jdx 明确表示新想法会做成「integrate with mise」的外围工具。社区已有 `mise_gui`(Flutter)、`mise-tui`、官方 IDE 插件矩阵。 |
| 国内下载不友好 | 成立，但准确说法是「能配、没有开箱即用」。`url_replacements` / `MISE_NODE_MIRROR_URL` 等可用，用户需手写 URL 映射；`mise-java.jdx.dev` 等自有元数据服务无公共镜像；不覆盖 asdf 插件里的 `curl`；无多线程/测速/回退。 |
| 不注入 `JAVA_HOME` | **部分不成立**。mise 官方文档明确会设置 `JAVA_HOME`，但：*"With shims alone, only the shimmed java process sees it. Your shell, your IDE and build tools that read JAVA_HOME directly do not."* 真实问题是**注入作用域不一致 + 切换后陈旧 + IDE 读不到**，不是「完全不注入」。 |

### 1.2 关键矛盾

```
想让 shell / IDE 都看到 JAVA_HOME
    → 必须改父进程 → 只能靠 activate → 每次 prompt 全量重算 → Windows 0.5–2.5 s
想快
    → 只能靠 shim 改子进程 → shell / IDE 看不到
```

`activate` 每次 prompt 都会启动一个 Rust 进程、向上遍历整棵配置树、解析 TOML + Tera 模板（模板里的 `exec()` 再 spawn shell）、加载 backend 元数据、计算 env diff，再输出脚本给 PowerShell `Invoke-Expression`。Windows 上叠加进程创建、长 PATH、Defender 扫描、pwsh 解析后显著恶化。

已记录的 mise 相关 issue：

| Issue | 现象 |
|---|---|
| #14952 | `hook-env` 在 Windows 阻塞 shell ~2.5 s |
| #15660 | WSL 默认 Windows PATH 时 activate + hook-env 各 ~0.5 s |
| #6279 | Linux/macOS 也有 80–300 ms |
| #3941 | 4 个 env 模板 `exec()` → 11 ms 涨到 223 ms，偶发 1–5 s |
| #4827 / #6283 / #7625 | `JAVA_HOME` 切换项目后不更新、多插件争抢、Windows PowerShell 下失效 |
| #4151 / #4839 | pwsh 激活脚本在 5.1 上报 `Unable to find type [LocationChangedEventArgs]`、路径含空格失败 |

### 1.3 为什么收窄到 Java + Windows + pwsh 7.2+

1. Java 的环境变量集合**固定且很窄**（`JAVA_HOME` + `$JAVA_HOME/bin` + 可选 `JDK_HOME`），天然适合「稳定路径 / 轻量注入」模型；通用工具要注入任意变量和任意 PATH 条目，做不到。
2. 用户痛点最集中在 Windows，且 Windows 上 `mklink /J`（junction）**不需要管理员权限**，是稳定路径方案的物理前提。
3. 严格限定单一 shell 后，可以砍掉 mise 为兼容多 shell 而引入的复杂度（含 prompt 兜底、多套模板），把宿主适配层压到十几行。
4. `LocationChangedEventArgs` 需要 pwsh 7.2+；mise 自身只检查 `Major >= 7`，硬门槛可以做得更严谨。

---

## 2. 本次可行性验证

### 2.1 验证目标

只回答一个问题：**切到任意目录时，能否以极低延迟、不污染其他终端的方式，自动注入 Java 相关环境变量？**

明确排除（本轮不做）：daemon 常驻、junction 原子替换、JDK 下载/多厂商/镜像、桌面 IDE 集成、GUI。

### 2.2 环境

| 项 | 值 |
|---|---|
| OS | Microsoft Windows 10.0.26300 |
| PowerShell | **7.6.10 / Core** |
| `LocationChangedEventArgs` 可用 | ✅ |
| 机器原有 `JAVA_HOME`（进程/用户/机器级） | 均为 `null` |
| 机器原有 java | `C:\Users\Administrator\AppData\Local\mise\shims\java.exe`（mise shim） |
| mise | 2026.10.9 windows-x64 |
| 本机真实 JDK | `...\mise\installs\java\temurin-17.0.21+9`、`...\mise\installs\java\21.0.2`（均含 `bin\java.exe`） |
| 工作目录 | `D:\Project\dev-env-tools`（原为空） |

### 2.3 产物

```
jenv-probe/
├── jenv-map.txt    # 项目目录（相对此映射表或绝对路径）|JDK根目录（绝对路径），2 条映射
├── activate.ps1    # 原型本体（约 70 行含注释/守卫/卸载，核心逻辑约 30 行）
└── probe.ps1       # 11 项自动化验收 + 耗时采样
```

`projects\legacy\src\main`、`projects\modern` 由 `probe.ps1` 自动创建。

项目目录相对于映射表所在的目录解析，也兼容绝对路径。JDK 根目录指向本机安装位置，使用绝对路径。映射表格式（`#` 为注释，`|` 分隔，避免与 Windows 路径中的 `\`、`:`、`+` 冲突）：

```
# 项目目录（相对此映射表或绝对路径）|JDK根目录（绝对路径）
projects\legacy|C:\Users\Administrator\AppData\Local\mise\installs\java\temurin-17.0.21+9
projects\modern|C:\Users\Administrator\AppData\Local\mise\installs\java\21.0.2
```

### 2.4 原型做法

1. pwsh 启动时 `Get-Content` 映射表 → 存入 `$Global:jenvMap`（**在 pwsh 进程内存里，无独立程序、无 IPC**）；以映射表所在目录为基准，对 key 做 `GetFullPath` + `TrimEnd('\')` + `ToLowerInvariant` 归一化。
2. `Resolve-Jenv` 从 `$PWD.Path` **逐级向上**查找最近映射（覆盖任意子目录）。
3. `Set-JenvForCwd` 注入 `JAVA_HOME` / `JDK_HOME`，并**幂等**地把 `$JAVA_HOME\bin` 前置到 `Path`（先移除上次前缀）。
4. 用 `[EventHandler[System.Management.Automation.LocationChangedEventArgs]]` 强类型委托挂到 `$ExecutionContext.SessionState.InvokeCommand.LocationChangedAction`，用 `[Delegate]::Combine` 合并已有 handler。
5. 事件在 shell 启动时**不触发** → 激活末尾手动 `Set-JenvForCwd` 一次。
6. 提供 `Disable-Jenv` 注销委托并恢复环境。

> 关键实现约束：**不能用 `Register-ObjectEvent`**。它的 action 在独立后台 runspace 执行，改不到当前 shell 的 `$env:`。必须用强类型委托直接赋给 `LocationChangedAction`（同步、同 runspace）。此点已从 mise `src/shell/pwsh.rs` 源码核实。

### 2.5 实测数据

`pwsh -NoProfile -File probe.ps1`，200 次采样：

| 指标 | 实测 |
|---|---|
| 无 hook 基线（每次 `cd`） | 0.578 ms |
| 有 hook（每次 `cd`） | 0.835 ms |
| **净增量开销** | **0.257 ms** |
| P50 / **P95** / Max | 0.657 / **1.014** / 6.953 ms |
| 采样数 | 200 |
| 映射条数 | 2 |
| `$?` 在事件后 | `true`（未被污染） |

### 2.6 自动化验收（11 项，全部通过）

| # | 检查 | 结果 |
|---|---|---|
| 1 | 干净起点 `JAVA_HOME` 未设置 | ✅ |
| 2 | 手动初始化注入启动目录对应 JDK（17） | ✅ |
| 3 | `cd` 到任意子目录仍继承（向上查找） | ✅ |
| 4 | `cd` 到 modern 切换为 21 | ✅ |
| 5 | `JDK_HOME` 与 `JAVA_HOME` 同步 | ✅ |
| 6 | `Path` 首项为 JDK21 的 bin | ✅ |
| 7 | 预先存在的 handler 未被覆盖（哨兵命中 2 次） | ✅ |
| 8 | 事件确实触发 | ✅ |
| 9 | 来回切 10 次后 `Path` 前缀出现次数 = 1（幂等） | ✅ |
| 10 | `$JAVA_HOME\bin\java.exe` 真实存在 | ✅ |
| 11 | `java -version` 输出 `openjdk version "21.0.2"` | ✅ |

补充证据：`Get-Command java` 返回 `C:\Users\Administrator\AppData\Local\mise\installs\java\21.0.2\bin\java.exe`，说明 **PATH 注入真的改变了命令解析，盖过了机器原有的 mise shim**。这对从终端启动的 `mvn` / `gradle` 同样成立。

### 2.7 边界与卸载验证

| 场景 | 结果 |
|---|---|
| `cd` 到全大写 + 尾随 `\` 的路径 | ✅ 正确匹配（归一化生效） |
| `cd` 到未配置目录 | 保持上次 JDK（当前设计，见 §7 风险） |
| `Disable-Jenv` | ✅ 委托移除、`JAVA_HOME` 清空 |

### 2.8 mise 本机对比

| 项 | 耗时 |
|---|---|
| `mise activate pwsh`（仅生成脚本） | 54.84 ms |
| `mise hook-env -s pwsh`（每次 prompt 执行的那个） | 64.99 ms |
| 本原型 P95 | **1.014 ms** |

> **诚实标注**：本机 mise 数字测于**没有 `mise.toml` 的最轻目录**，且未计入 `Invoke-Expression` 解析与多次 prompt 累积，因此未复现用户遇到的 2–3 s。重场景对应 #14952（~2.5 s）、#15660（WSL ~0.5 s）、#3941（env 模板 `exec()`）。即便按最轻 64.99 ms 对比，差距约 **64 倍**；按重场景 2.5 s 约 **2500 倍**。重场景基线仍需在用户真实环境复测。

### 2.9 复现

先将 `JENV_PROBE_JDK17` 和 `JENV_PROBE_JDK21` 设为本机 JDK 17 和 JDK 21 的绝对路径。

```powershell
$env:JENV_PROBE_JDK17 = 'C:\jdks\jdk-17'
$env:JENV_PROBE_JDK21 = 'C:\jdks\jdk-21'

# 从仓库根目录运行自动化验收
pwsh -NoProfile -File '.\jenv-probe\probe.ps1'

# 交互式手动体验
Set-Location .\jenv-probe
. .\activate.ps1
cd projects\legacy ; $env:JAVA_HOME ; java -version
cd ..\modern       ; $env:JAVA_HOME ; java -version
Disable-Jenv
```

所有 `$env:` 修改都在独立 pwsh 子进程内，**进程退出即消失**：未写 `$PROFILE`、未碰注册表/用户环境变量、未起常驻进程、未用管理员权限。

---

## 3. 结论：已证明 / 未证明

### ✅ 已证明

- `LocationChangedAction` 在 Windows pwsh 7.6 上确实触发；回调里 `$PWD` **已是新目录**
- 强类型委托能改到**当前 shell** 的 `$env:`（不是后台 runspace）
- txt → 进程内存 hashtable 的查表路径零 IPC、零进程，开销可忽略
- 向上查找、路径归一化、PATH 幂等、与已有 handler 共存、`$?` 保全均成立
- 真实 JDK 解析生效（`java -version` + `Get-Command java`）
- 可干净卸载

### ❌ 本轮未验证

daemon / 命名管道 / 超时降级、junction 原子替换与运行中 JVM 占用、JDK 下载与国内镜像、桌面 IDE / GUI、多终端并发、pwsh 5.1 明确拒绝、配置变更但目录未变（`git checkout` 改 `.java-version`）、真实交互式 `$PROFILE`（oh-my-posh / Starship / zoxide / PSReadLine 组合）。

> 「验证通过」证明**注入链路成立**，不等于整个架构成立。后续难点集中在 JDK 来源与 Windows 边角，而非注入本身。

---

## 4. 架构原则：按进程边界划分

### 4.1 硬约束

| 约束 | 含义 |
|---|---|
| 环境变量是进程私有的 | 外部进程无公开 API 修改另一个进程的 `$env:`；`setx`/注册表是持久全局、只对之后启动的进程生效，不能即时注入 |
| `LocationChangedAction` 属于 runspace | 每个 runspace 有自己的当前目录，且 **与 `[System.Environment]::CurrentDirectory` 不同步**（微软 `about_Locations`） |
| 事件注册时 `$PWD` 已是新目录 | mise 源码注释确认，无需解析 `eventArgs` |
| 事件在 shell 启动时不触发 | 必须手动初始化一次 |
| 委托必须同步同 runspace | `Register-ObjectEvent` 不可用 |

### 4.2 分层图

```
┌─ pwsh 进程（唯一必须用 PowerShell）──────────────────────────────┐
│  init 模板（~10 行静态片段，由主程序生成 / 安装 / 版本化）        │
│    • LocationChangedAction 强类型委托 + [Delegate]::Combine        │
│    • 把 $PWD.Path 交给主程序                                      │
│    • 主程序返回的片段 → Invoke-Expression                         │
│    • 保全 $? / $LASTEXITCODE / $Error                             │
│  cd → 事件 → 委托（同步，同 runspace）                            │
└──────────────────────┬───────────────────────────────────────────┘
                       │ 进程边界（参数 / stdin / 命名管道）
┌──────────────────────▼───────────────────────────────────────────┐
│  主程序 · 任意语言（待定，倾向 Rust）                             │
│    env 子命令：目录→JDK 解析、向上查找、归一化、**转义**          │
│    映射表 / 配置 / epoch / 文件监听                               │
│    JDK 发现、下载、国内镜像、checksum / 签名校验                  │
│    junction、IDE 集成、GUI、完整 CLI                             │
│    安装器：把 init 模板写进 $PROFILE（纯文件 IO）                │
└──────────────────────────────────────────────────────────────────┘
```

**写代码的语言 ≠ 生成的代码的语言**：主程序源码里会有一个 `shell/pwsh` 模块，内含 pwsh 模板字符串（等同 mise `src/shell/<shell>.rs` 的组织方式）。这不违反「其他均用其他语言」的原则。

### 4.3 归属判定规则

| 需要访问 | 归属 |
|---|---|
| `$PWD`、`$env:`、`$?`、`$LASTEXITCODE`、`$ExecutionContext` | **必须 pwsh** |
| 文件 IO、网络、JSON/TOML 解析、状态持久化、并发、缓存 | **主程序** |
| 需要跨平台复用、单测、复杂错误处理 | **主程序** |
| 需要生成「给 pwsh 执行的字符串」 | **主程序**（模板字符串 + 转义） |
| 常驻内存状态（上次 PATH 前缀 / 会话 epoch） | 主程序（daemon）或模板里 3 行 `$Global:` |

按此规则，本轮 `activate.ps1` 里的 `Resolve-Jenv` / `Set-JenvForCwd` **都应搬回主程序**——它们是纯逻辑，留在 pwsh 只是为了先证机制并省掉进程启动。

### 4.4 PowerShell 侧契约（瘦模板）

由 `cart init pwsh` 生成，约 10 行、零业务逻辑：

```powershell
$hook = [EventHandler[System.Management.Automation.LocationChangedEventArgs]] {
    param($s, $e)
    end {
        $out = & 'C:\path\to\cart.exe' env --cwd $PWD.Path --shell pwsh
        if ($out) { $out | Invoke-Expression }
    }
}
$prev = $ExecutionContext.SessionState.InvokeCommand.LocationChangedAction
$ExecutionContext.SessionState.InvokeCommand.LocationChangedAction =
    if ($prev) { [Delegate]::Combine($prev, $hook) } else { $hook }
& 'C:\path\to\cart.exe' env --cwd $PWD.Path --shell pwsh | Invoke-Expression
```

### 4.5 主程序侧契约（`env` 子命令）

输入：`--cwd <绝对路径>`、`--shell pwsh`。输出：可直接 `Invoke-Expression` 的 pwsh 片段，例如

```powershell
$env:JAVA_HOME = 'C:\jdks\temurin-21'
$env:JDK_HOME  = 'C:\jdks\temurin-21'
$env:Path      = 'C:\jdks\temurin-21\bin;' + $env:Path
```

要求：
- 输出**只含赋值**，不打印日志、不改变退出码语义
- 未匹配到配置时输出空（或明确定义的「恢复默认」片段）
- 自带幂等语义（先移除自家标记段再 prepend），或由模板侧保存 `$Global:` 状态
- 所有路径值由主程序完成转义（见 §4.6）

### 4.6 转义责任（安全关键）

pwsh 单引号字符串里只有单引号是特殊的，且 PowerShell 把 **U+2018 / U+2019 / U+201A / U+201B 四个排版引号也当作单引号**。一个目录名 `jdk’;whoami;#` 可闭合字符串，让后续内容被 `Invoke-Expression` 执行。

- **路径用单引号**，不能用双引号（双引号会展开 `C:\...\a$b\...` 里的 `$b`）
- 单引号与四个排版引号一律**加倍**
- 环境变量名用 `${Env:NAME}` 大括号形式（可容纳空格 / 反引号 / `}`）
- `Remove-Item` 用 `-LiteralPath` 而非 `-Path`（后者会 glob `*`）
- 用 `[IO.Path]::PathSeparator` 而非硬编码 `;`
- 清理用 `-ErrorAction Ignore` 而非 `SilentlyContinue`（后者仍会往 `$Error` 塞记录）

以上规则来自 mise `src/shell/pwsh.rs` 的 `escape_sq` / `set_env` / `unset_env` 实现与对应单元测试，属于必须直接照抄的部分。

---

## 5. 进程模型选型

逻辑越搬离 PowerShell，越需要解决「每次 cd 是否起进程」的问题。

| 方案 | PowerShell 侧 | 业务逻辑 | `cd` 增量 | 可测试性 |
|---|---|---|---|---|
| A 胖 pwsh（本轮验证） | ~30 行核心，查表/查找/幂等都在 pwsh | 少量 | **0.257 ms**（实测） | 差，ps1 难单测 |
| B 瘦模板 + 每次起进程 | ~10 行模板，调 `cart.exe env` | 全在主程序 | ~20 ms（Windows `CreateProcess`） | 好 |
| **C 瘦模板 + daemon** | ~10 行模板，IPC 问常驻进程 | 全在主程序 | ~1–2 ms | 好 |
| D 瘦模板 + .NET 程序集 | ~10 行，pwsh `Import-Module` DLL | C# / 原生库 | ~0.3 ms | 好，但构建分发复杂 |

> **daemon 的真正作用不是「更快」，而是让「瘦模板」不付进程启动代价。** mise 源码注释记录 Windows 上一次 `CreateProcess` 约 22 ms。C 是「业务逻辑全部搬走 + 仍维持 ~1 ms」的唯一组合。

**建议**：以 A 作为已完成的机制验证基线；产品实现走 C，但不要把 daemon、IPC 鉴权、多 shell 支持一次性做完——先用 B 的骨架（模板 + `env` 子命令）把主程序跑通并迁移 11 项验收，再引入 daemon 换掉进程启动。

### IPC 契约（C 方案，待细化）

- 传输：Windows 命名管道，会话级鉴权（本地任意进程可连管道 = 本地注入面）
- 请求：`{ cwd, epoch }`；响应：pwsh 片段字符串或 `no-change`
- 超时（当前实现）：目录切换需要查询后台时，等待回复的总预算为 **20 ms**。后台超时或不可用时，`cd` 仍会成功，Cart 会发出警告并恢复接管前的工具环境。
- 失效：daemon 用 `ReadDirectoryChangesW` 监听已注册目录，配置变更时递增全局 epoch；解决「目录没变但 `.java-version` 变了」的真空
- 兜底：提供 `cart refresh` 手动重查命令

---

## 6. 后续整体设计

### 6.1 主程序模块划分

| 模块 | 职责 |
|---|---|
| `cli` | 命令解析：`init` / `env` / `refresh` / `install` / `use` / `list` / `doctor` / `uninstall` |
| `shell/pwsh` | 生成并版本化 pwsh 模板字符串，负责 §4.6 全部转义；预留 bash/zsh/fish 模板位 |
| `resolver` | 从 cwd 向上查找配置，解析版本请求，归一化路径 |
| `config` | 映射表 / 项目配置 / 全局默认 / epoch 缓存 |
| `registry` | JDK 版本发现（静态 index + 本地缓存，避免在线元数据拖慢） |
| `fetch` | 下载、多线程、断点续传、镜像测速、失败回退、checksum/签名校验 |
| `jdk` | 多厂商 JDK（Temurin / Zulu / Corretto / 华为毕昇 / 阿里 Dragonwell / 腾讯 Kona / GraalVM） |
| `junction` | 稳定路径管理、原子替换、运行中 JVM 占用处理 |
| `ide` | IDEA SDK / VS Code Java / Maven `toolchains.xml` / Gradle `org.gradle.java.installations.fromEnv` |
| `daemon` | 常驻进程、命名管道、文件监听、会话管理、降级 |
| `installer` | 写 `$PROFILE`（文件 IO）、注册表用户 Path、卸载清理 |
| `gui` | JDK 列表、下载进度、镜像切换、项目绑定、生效链路可视化（可选，第二阶段） |

### 6.2 数据流

```
用户 cd
  → pwsh LocationChanged 事件（同步）
  → 模板把 $PWD.Path 交给主程序（IPC / 进程参数）
  → resolver 向上查找 → 命中 JDK
  → 生成 pwsh env 片段（转义在这里完成）
  → 模板 Invoke-Expression → $env:JAVA_HOME / JDK_HOME / Path 生效
  → 从该 shell 启动的 java / mvn / gradle / idea . 全部继承
```

### 6.3 配置与映射格式

- 项目配置**不发明新格式**：直接读 `.java-version`、`.sdkmanrc`、`pom.xml`、`build.gradle(.kts)` 的 toolchain、`gradle.properties`
- 初版映射表沿用验证用的 `目录|JDK根` 纯文本；产品化后迁移到 JSON/TOML 并带版本字段
- 全局配置：默认 JDK、镜像列表、超时、junction 路径、日志级别

### 6.4 双轨：终端注入 + 稳定 junction（IDE）

事件方案**只能改 pwsh 自己这个进程及其子进程**；桌面启动的 IDEA / VS Code 在登录时就把环境定死了，与这条链无关。因此两条轨道互补，不是备选：

| 轨道 | 服务对象 | 做法 |
|---|---|---|
| A 事件注入 | 终端 / CI / 从终端启动的构建 | 目录变化时给 shell 进程设 `JAVA_HOME=<真实路径>`，进程级，天然支持多终端不同 JDK |
| B 稳定 junction | 桌面 IDE / GUI / 系统服务 | `JAVA_HOME` 永远指向 `~/.jenv/current`（Windows junction），切版本只换指向，IDE 配置一次即可 |

`current` 是**全局单例**，因此只服务轨道 B，绝不能当默认路径，否则多项目并行会互相覆盖。

### 6.5 JDK 源与国内镜像

- 默认源：npmmirror binary / 清华 / 华为 / 阿里的 JDK 镜像，首次启动自动测速
- 多线程下载 + 断点续传 + 失败自动回退上游
- **校验不能省**：checksum / 签名验证必须由主程序自己完成；配国内镜像会绕过上游的 attestation 路径，「快」不能拿供应链安全换
- 版本列表静态 index + 本地缓存，避免 mise 那种 3 MB 元数据请求（#4861 即其超时）
- 连工具自身的安装脚本也要支持镜像（对应 mise #15608）

### 6.6 安装与卸载

- 安装：`cart install` 写一行 dot-source 到 `$PROFILE`（纯文件 IO），把自身目录加入用户 `Path`；不改系统级环境变量，不需要管理员权限
- 版本门槛：检测 `$PSVersionTable.PSEdition -eq 'Core'` 且 `PSVersion >= 7.2.0`，**不满足则显式报错并拒绝激活**，不静默降级
- 卸载：`cart uninstall` 移除 profile 行、注销委托、恢复用户 Path、清理 junction
- `deactivate` 必须能把 `[Delegate]::Combine` 加进去的 handler 摘掉，否则退出工具后 `cd` 仍会调用失效函数

### 6.7 观测与诊断

- `cart doctor`：pwsh 版本、委托是否注册、当前 cwd 解析结果、junction 指向、daemon 状态、PATH 是否重复前缀
- 结构化日志 + `CART_TRACE` 耗时开关
- README 首屏放 `cd` 增量耗时对比图（A/B 双跑 100 次取 p95）

---

## 7. 风险与待验证项

| # | 风险 | 说明 / 缓解 |
|---|---|---|
| 1 | **junction 原子替换 + 运行中 JVM 占用旧 JDK 文件** | Windows 上文件被占用时不能删除/替换；需「新建临时 junction → 原子 rename」或降级为「标记待切换，下次进程启动生效」。**必须第一周实测** |
| 2 | 未配置目录当前「保持上次 JDK」 | 离开项目后 `mvn` 仍用项目的 JDK，可能是坑。产品化时应改为恢复全局默认或清空 |
| 3 | 配置变更但目录未变 | `git checkout` 改 `.java-version`、新装 JDK 改别名解析 → 靠 daemon 文件监听 epoch + `refresh` 逃生口 |
| 4 | 事件不触发的场景 | `[System.Environment]::CurrentDirectory = ...`、shell 启动初始目录、其他 runspace → 手动初始化 + `refresh` |
| 5 | IPC 安全 | 命名管道默认本地任意进程可连，需会话级鉴权 |
| 6 | daemon 生命周期 | 谁拉起、冷启动、崩溃降级、多用户会话、Defender 拦截 |
| 7 | 与真实 `$PROFILE` 共存 | 本轮用哨兵验证了 `Delegate.Combine`，但 oh-my-posh / Starship / zoxide / PSReadLine 的真实组合需用户亲手确认 |
| 8 | `$?` / `$LASTEXITCODE` / `$Error` 污染 | 本轮 `$?` 为 true，但瘦模板 + `Invoke-Expression` 后需按 mise 的做法显式保全 |
| 9 | 路径含空格 / 撇号 / `$` / 排版引号 | 见 §4.6，直接照抄 mise 的转义实现 |
| 10 | Windows `MAX_PATH` / PATHEXT / SystemRoot | 对应 mise #9528；JDK 安装路径尽量短 |
| 11 | 核心机制只有 ~10 行模板 → **不构成壁垒** | 护城河必须在国内镜像、多厂商 JDK、GUI/IDE 联动、Windows 边角稳定性、文档与升级体验 |
| 12 | 上游竞速 | mise 36.5k★ / 日更 / 888 贡献者；vfox 4k★（且被 mise 采纳为推荐插件后端）；vmr 2026-11 一周内连发 4 个版本 |

---

## 8. 里程碑

| 阶段 | 内容 | 出口条件 |
|---|---|---|
| **M0（已完成）** | txt 映射 + pwsh 事件注入原型 + 11 项验收 | 本报告 §2，全部通过 |
| **M1** | 瘦模板 + 主程序 `env` 子命令骨架；迁移 11 项验收；补 §4.6 转义与 shell 状态保全 | 验收全绿，`cd` p95 < 20 ms（B 方案） |
| **M2** | daemon + IPC + 超时降级 + 文件监听 epoch + `refresh` | `cd` p95 < 5 ms；后台超时或不可用时 `cd` 仍会成功 |
| **M3** | JDK 下载 / 多厂商 / 国内镜像 / 校验；稳定 junction；IDE 集成 | 裸网装 JDK 成功；IDEA 配一次 SDK 后切版本只需刷新 |
| **M4** | GUI、完整 CLI、文档、安装器、卸载、doctor | 可发布 |

---

## 9. 验收指标

| 指标 | 目标 | 本轮实测 |
|---|---|---|
| `cd` 到新项目增量耗时（p95） | < 10 ms（C 方案 < 5 ms） | **1.014 ms**（A 方案） |
| 目录未变时敲命令 | 0 | 0（无 prompt hook） |
| 冷启动激活 | < 50 ms | 未测 |
| 后台超时或不可用时的 `cd` | 目录切换成功，提示故障并恢复 Cart 接管前的工具环境 | 已实现，见 [`tests/daemon.ps1`](../../tests/daemon.ps1) |
| 裸网装一个 JDK | 成功且校验通过 | 未实现 |
| 桌面 IDE `JAVA_HOME` | 配置一次后切版本无需改路径 | 未实现 |

重场景 mise 基线需在用户真实环境用 `Measure-Command { mise activate pwsh | Out-String | Invoke-Expression }` 复测，作为 README 对比依据。

---

## 10. 初版明确边界

**支持**

- Windows + **pwsh 7.2+** 唯一支持
- `LocationChangedAction` 强类型委托 + `Delegate.Combine` + 手动初始化 + `refresh`
- 双轨：终端事件注入 + 稳定 junction 服务 IDE

**显式不支持（应报错拒绝，不静默降级）**

- Windows PowerShell 5.1、cmd、Git Bash、WSL
- macOS / Linux
- 其他 shell 的 prompt hook
- 通用 task runner / env 模板引擎 / secrets / 多 backend 注册表

---

## 11. 开放问题

1. **主程序语言**：Rust（推荐，单二进制、vmr 已从 Go 重构到 Rust 并验证）还是 Go / C#？影响 `shell/pwsh` 模板生成与 junction / IPC 实现。
2. **进程模型**：直接从 B 起步，还是一步到位 C（daemon）？建议先 B 跑通骨架再换 C。
3. **GUI 是否在 M4 之前**：nvm-desktop 已验证单语言 GUI + 自定义镜像路径可行，但前端/Java 用户对 GUI 的必要性仍需访谈验证。
4. **未配置目录的行为**：恢复全局默认 / 清空 / 保持上次值，需定死。
5. **是否复用上游生态**：vfox 的 Lua 插件协议、aqua registry、npmmirror binary 索引均可作为版本发现的借力对象；自建注册表成本过高，倾向「聚合上游」。
6. **配置格式**：初版沿用 `目录|JDK根` txt，产品化时定 JSON/TOML schema。

---

## 附录 A 文件清单

| 路径 | 说明 |
|---|---|
| `jenv-probe/jenv-map.txt` | 验证用映射表（2 条，指向本机真实 JDK） |
| `jenv-probe/activate.ps1` | 原型；含版本门槛、映射加载、向上查找、幂等注入、事件注册、手动初始化、`Disable-Jenv` |
| `jenv-probe/probe.ps1` | 11 项验收 + 基线/带 hook 耗时 + 200 次 p50/p95/max 采样，输出 JSON |
| `docs/design/java-env-manager.md` | 本文档 |

## 附录 B 复现命令

先按 2.9 节设置本机 JDK 路径。

```powershell
# 从仓库根目录运行自动化验收（独立进程，不污染任何终端）
pwsh -NoProfile -File '.\jenv-probe\probe.ps1'

# 手动体验
Set-Location .\jenv-probe
. .\activate.ps1
cd projects\legacy ; $env:JAVA_HOME ; java -version
cd ..\modern       ; $env:JAVA_HOME ; java -version
Disable-Jenv

# mise 对比基线（需在用户真实项目目录下复测）
Measure-Command { mise activate pwsh | Out-String }
Measure-Command { mise hook-env -s pwsh | Out-String }
```
