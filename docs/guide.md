# Cart 使用手册

[返回首页](../README.md) · [安装与升级](#安装与升级) · [版本与配置](#版本与配置) · [命令行参考](#命令行参考) · [桌面操作](#桌面操作) · [常见问题](#常见问题)

Cart 在 Windows x64 上管理开发工具。命令行程序是 `cart.exe`，桌面程序是 `cart-gui.exe`。两者共用工具目录和配置文件，可以在桌面安装 JDK，在终端为项目选版本，再回到桌面查看结果。

| 要做的事 | 命令行示例 | 桌面入口 |
| --- | --- | --- |
| 下载安装 Java 21 | [`cart install java@21`](#cart-install) | [工具 → 安装版本](#安装或导入内置工具) |
| 为当前项目指定 Java | [`cart use java@21`](#cart-use) | [项目 → 项目名 → 添加项目 → Java](#为项目选择版本) |
| 补齐已有项目的工具 | [`cart install`](#cart-install) | [项目 → 一键安装](#补齐项目缺少的版本) |
| 查看选中版本及来源 | [`cart list --details`](#cart-list) | [项目](#为项目选择版本) |
| 设置 Windows 用户默认版本 | [`cart use -g java@21`](#cart-use) | [工具 → 选择默认版本](#设置和撤销全局默认版本) |
| 撤销项目选择 | [`cart unuse java`](#cart-unuse) | [项目 → 取消当前目录设置](#为项目选择版本) |
| 导入本地安装包 | [`cart import java@21.0.2 'E:\packages\jdk.zip'`](#cart-import) | [工具 → Java → 导入安装包](#安装或导入内置工具) |
| 卸载本机版本 | [`cart uninstall java@17.0.12`](#cart-uninstall) | [工具 → 已安装 → 卸载版本](#卸载本机工具版本) |
| 安装 Maven 或 Gradle | [`cart install maven@3.9`](#cart-install) | [工具 → 安装版本](#安装或导入内置工具) |
| 管理额外的工具 | [编辑 `tools.toml`](#自定义工具规则) | [工具 → 自定义 → 添加工具](#添加自定义工具) |
| 核对实际版本 | [`cart doctor`](#cart-doctor) | [设置 → 项目诊断](#自动切换与项目诊断) |
| 只为一条命令换版本 | [`cart exec java@25 -- java -version`](#cart-exec) | 在终端执行 |

## 安装与升级

1. 从本仓库的 Releases 获取 `cart-<版本>-windows-x64-setup.exe`，也可以[从源码生成安装包](development.md#构建安装包)。启动向导，选择简体中文或 English。下文使用中文界面的按钮名称。
2. 选择程序目录和工具目录。安装器将程序目录加入当前用户的 `Path`，并将工具目录的绝对路径写入用户环境变量 `CART_INSTALL_ROOT`。
3. 选择是否启用 PowerShell 自动切换和后台加速。首次安装默认勾选两项。自动切换需要 [PowerShell 7.2 或更新版本](https://learn.microsoft.com/powershell/scripting/install/install-powershell-on-windows) 和完整语言模式。只用桌面或 CLI 时可以跳过这一步。
4. 首次交互安装默认勾选「将工具目录加入 Windows Defender 排除项」。启用后 Defender 会跳过对该目录的相应扫描，需要管理员授权。希望保留扫描时取消勾选即可。静默安装跳过此操作。
5. 从开始菜单打开 **Cart**，或重新打开终端运行 `cart list`。已经打开的 IDE 也需要重启才能读取新的用户环境。

| 位置 | 默认路径 | 内容 |
| --- | --- | --- |
| 程序目录 | `%LOCALAPPDATA%\Programs\cart` | `cart.exe`、`cart-gui.exe` 和工具启动器 |
| 工具目录 | `%LOCALAPPDATA%\cart\data` | 已安装的版本、`tools.toml`、下载缓存和自定义图标 |
| 项目配置 | `<项目目录>\cart.toml` | 可随项目提交的精确版本 |

首次安装时如果已有有效的 `CART_INSTALL_ROOT`，向导会优先使用它。程序目录和工具目录可以不同。工具目录使用不含分号的绝对路径。

### 终端集成

安装器会创建 `java.exe`、`node.exe`、`go.exe` 和 `python.exe` 启动器（shim）。CMD 和未激活 Cart 的 PowerShell 也可以使用它们，前提是 `Path` 先找到这些启动器。启动器在调用工具时选择版本。要让 `JAVA_HOME` 等变量随目录在当前终端内变化，请启用 [PowerShell 自动切换](#cart-init-pwsh)。

### 重装与升级

等待正在进行的任务结束或取消，关闭 Cart 窗口，再运行安装器。重装沿用已有目录和集成选项，升级时会停止本次安装在当前登录会话中的旧后台。更换工具目录需要先卸载再安装。静默安装可用 `/CARTDAEMON=0` 或 `/CARTDAEMON=1` 指定是否启用后台，用 `/CARTSTARTUPNOTICE=0` 关闭当次安装为交互式 CMD 和旧版 PowerShell 配置的启动提示。

### 卸载

如需还原工具的全局默认设置，先对这些工具执行 [`cart unuse -g <工具>`](#cart-unuse)。关闭 Cart，在 Windows「已安装的应用」中卸载，或运行程序目录的 `unins000.exe`。可选择清理安装器添加的用户 `Path` 项、恢复原 `CART_INSTALL_ROOT` 和删除安装器记录的临时日志。可用选项默认勾选，静默卸载沿用默认值。工具文件、下载缓存、`tools.toml`、项目配置和显式指定路径的安装日志会保留。

## 版本与配置

### 版本从哪里来

**安装**把工具放到本机，**选择**决定在哪个范围使用它。项目按工具逐个查找，从当前目录向上读取 `cart.toml`，每个工具采用最近的声明。没有项目声明时，Cart 启动器会尝试使用用户全局默认版本。项目指定的版本缺失时，应补齐该版本或修改选择。

例如，`shop` 约定使用 Java 21 和 Node.js 22。`shop\api` 需要另一个 JDK 和 Go，还要用本机导入的 Maven。

`shop\cart.toml`

```toml
[tools]
java = { distribution = "openjdk", version = "21.0.2" }
node = { version = "22.23.4" }
```

`shop\api\cart.toml`

```toml
[tools]
java = { distribution = "openjdk", version = "21.0.8" }
go = { version = "1.24.2" }
maven = { version = "3.9.9" }
```

进入 `shop\api` 或它没有单独配置的子目录后，Java 取 `21.0.8`，Node.js 继承 `22.23.4`。在 `api` 中运行 `cart unuse java` 后，Java 回到上级指定的 `21.0.2`。上级文件不受影响。

`cart.toml` 中的版本按字面值精确匹配。建议先运行 `cart use` 生成配置，再提交到版本库。自定义工具的入口规则放在本机的 [`tools.toml`](#自定义工具规则)，团队成员还需要在各自机器上配置并导入这些工具。

### 工具目录与版本号

下表中的路径相对于 `CART_INSTALL_ROOT`。手动放置工具时，保留发行包的内部结构，确保版本目录下能直接找到对应入口。

| 标识 | 内置下载来源 | 示例入口 | 额外设置的变量 |
| --- | --- | --- | --- |
| `java` | Eclipse Temurin JDK | `java\21.0.2\bin\java.exe` | `JAVA_HOME`、`JDK_HOME` |
| `node` | Node.js 官方发行版 | `node\22.14.0\node.exe` | 无 |
| `go` | Go 官方工具链 | `go\1.24.2\bin\go.exe` | 无 |
| `python` | Python.org 的标准 CPython | `python\3.13.2\python.exe` | 无 |
| `maven` | Apache Maven | `maven\3.9.9\bin\mvn.cmd` | `MAVEN_HOME` |
| `gradle` | Gradle 官方二进制发行包 | `gradle\8.14.3\bin\gradle.bat` | `GRADLE_HOME` |
| `pnpm` | pnpm 官方 Windows x64 发行包 | `pnpm\10.15.0\pnpm.exe` | 无 |
| `bun` | Bun 官方 Windows x64 发行包 | `bun\1.3.0\bun.exe` | 无 |

版本号由 1 到 4 段十进制数字组成，以点分隔，各段不带多余前导零。目录名直接使用版本号，例如将旧目录 `java\openjdk-21.0.2` 改为 `java\21.0.2`。手动调整后执行 `cart refresh`。`cart list` 根据目录发现版本，实际程序版本可用 `cart doctor` 核对。

| 使用位置 | 输入 `21` 或 `1.24` 时 | 输入三段或四段数字时 |
| --- | --- | --- |
| `install` 指定内置工具 | 从官方列表中选该系列最新版本，`--exact` 可强制精确匹配 | 精确匹配 |
| `use` 选择内置工具 | 优先选本地匹配的最高版本 | 精确匹配 |
| `use` 选择自定义工具、`exec` 显式指定工具 | 一段取最高匹配版本。两段优先同名目录，再按前缀选最高版本 | 优先同名目录，再按前缀选最高版本 |
| `cart.toml`、`doctor` 指定版本 | 精确匹配 | 精确匹配 |
| `import` | 至少两段，填写完整版本 | 精确匹配 |

前缀按数字段比较。例如 `1.2` 匹配 `1.2.10`，不会匹配 `1.20.0`。Java 8 的 `install` 还接受 `8u382`，目录名和其他命令使用 `8.0.382`。

## 命令行参考

以下示例使用 PowerShell。命令格式中的 `<…>` 需要替换，`[…]` 表示可选，`|` 表示任选一项。路径含空格时请加引号。

[`帮助`](#帮助) · [`list`](#cart-list) · [`install`](#cart-install) · [`import`](#cart-import) · [`uninstall`](#cart-uninstall) · [`use`](#cart-use) · [`unuse`](#cart-unuse) · [`exec`](#cart-exec) · [`doctor`](#cart-doctor) · [`init pwsh`](#cart-init-pwsh) · [`refresh`](#cart-refresh) · [`open terminal`](#快捷启动项目) · [`update --check`](#检查-cart-更新)

### 帮助

```powershell
cart
cart -h
cart --help
cart --version
```

前三条命令显示用法和示例。`cart --version`、`cart -V` 和 `cart version` 输出 Cart 自身版本，均可在配置工具目录之前运行。激活 PowerShell 集成后，`cart` 还会负责更新当前会话的环境。

### cart list

```text
cart list [-g] [<工具>] [--details]
cart list [<工具>] --plain
cart list java[@主版本] --remote
cart list <go|node|python|maven|gradle|pnpm|bun>[@系列] --remote
```

```powershell
cart list
cart list java --details
cart list -g node
cart list -g --details
cart list java --plain
cart list java@21 --remote
cart list go@1.24 --remote
cart list node@22 --remote
cart list python --remote
```

| 参数 | 输出与用途 |
| --- | --- |
| 无参数 | 先按当前项目、父级项目、用户全局列出当前位置的选择，再列出其余已安装版本。加工具标识可过滤。 |
| `-g` | 按版本汇总本机安装、用户全局默认值和后台缓存中的项目引用。引用是内存快照，可能过时。后台不可用时依然显示安装与全局信息。 |
| `--details` | 展开路径、安装目录、入口所在目录和相关环境变量。可与 `-g` 组合。重定向输出也保留完整路径，设置 `NO_COLOR` 可关闭颜色。 |
| `--plain` | 仅输出本机版本，每行 `工具@版本<TAB>安装目录`，适合脚本。可按工具过滤，与 `-g`、`--details` 互斥。 |
| `--remote` | 放在工具参数之后，尝试刷新官方列表。每行按制表符分隔版本、发布方和发布标识。在线查询失败时可能带提示使用缓存。 |

远程列表支持内置工具。`cart list java --remote` 会查询多个 JDK 系列，只看特定系列可用 `java@21`。Java 的远程过滤接受主版本，其他工具可以指定数字版本前缀。远程查询可在安装工具前使用。

### cart install

```text
cart install
cart install <工具>@<版本> [--exact] [--reinstall]
```

#### 按项目补齐

在含有 `cart.toml` 的目录运行 `cart install`。它只读取当前目录的文件，复用已安装且入口存在的版本，按文件中的精确版本安装缺少的内置工具。内置版本的入口失效时，交互终端会在重装前请求确认。上级目录的要求需在上级目录执行同一命令。缺少自定义工具时，先[手动导入](#添加自定义工具)，再重新执行。处理途中遇错会停止，已完成的安装保留。

#### 安装指定版本

以下示例相互独立。安装本身不会写入项目选择。

```powershell
cart install java@21
cart install go@1.24
cart install go@1.20 --exact
cart install node@22.14.0
cart install python@3.13.2
cart install java@21.0.2 --reinstall
cart install maven@3.9
cart install gradle@8
cart install pnpm@10
cart install bun@1
```

- 指定系列时先查询官方列表。如果联网失败但有缓存，交互终端会显示缓存时间和具体版本，确认后继续。非交互调用遇到此情况会停止。
- `--exact` 按输入的版本号查询，适合 `1.20` 这类本身就是完整版本的请求。精确查询优先使用已有的发布信息。
- 同版本目录已存在时默认跳过。`--reinstall` 允许替换，覆盖已有目录前仍需交互确认。可同时使用 `--exact` 和 `--reinstall`，两项都放在工具参数之后。
- 官方安装会展示下载地址和校验信息。下载后校验发行包，检查安装布局和适用的程序版本，再放入目标目录。Maven 使用 SHA-512。Maven 和 Gradle 的运行需要与所选版本兼容的 Java，可安装后用 `cart doctor` 检查。

#### 从自定义工具切换到内置工具

升级后，已有的 Maven、Gradle、pnpm 或 Bun 自定义规则继续生效。首次主动安装相应的内置版本时，Cart 会预览覆盖操作并要求确认。安装成功后，旧规则从 `tools.toml` 移除，该标识由 Cart 统一管理。兼容的历史版本和项目版本配置可继续使用。同版本安装会替换目标目录，不兼容的全局默认版本需要先撤销或切换。取消或安装失败时可以继续使用原配置。

#### 续传和重试

下载中断后，执行提示中的精确版本命令，可复用 `.cart-downloads\partial` 中未下载完的文件。已校验的 ZIP 暂存在 `.cart-downloads\verified`，安装成功后通常会清理。若工具被占用导致替换失败，关闭占用程序，按提示重试。要在另一台机器上离线安装，可另存原始 ZIP，使用下一节的 `import`。

### cart import

```text
cart import <工具>@<完整版本> <ZIP或pnpm EXE路径> [--sha256 <摘要> | --sha512 <摘要>] [--reinstall]
```

从本机或移动介质导入内置工具。指定至少两段的完整数字版本。ZIP 根目录应直接包含工具入口，或包含唯一一个能找到入口的一级子目录。例如 JDK 包可包含 `bin\java.exe` 或 `jdk-21.0.2\bin\java.exe`。pnpm 也支持导入官方独立 EXE。

```powershell
cart import java@21.0.2 'E:\packages\jdk.zip'
cart doctor java@21.0.2
cart use java@21.0.2
```

有发布方提供的 SHA-256 时，可以在导入前核对。下例在终端中读取 64 位十六进制摘要。

```powershell
$digest = Read-Host '粘贴发布方提供的 SHA-256'
cart import node@22.14.0 'E:\packages\node.zip' --sha256 $digest
```

Cart 保留源文件并记录其摘要。若发布方提供 SHA-512，则传入 `--sha512`。摘要不符会在安装前停止。导入会检查安装布局，并可接收布局兼容的其他发行版 JDK。已有版本默认跳过，使用 `--reinstall` 可在确认后替换。自定义工具请使用[本地目录导入](#添加自定义工具)。

### cart uninstall

```text
cart uninstall <工具>@<完整版本> [--yes]
```

```powershell
cart uninstall java@17.0.12
```

删除本机已安装的某个精确版本。版本号必须与安装目录名完全一致；`java@21` 不会匹配 `java@21.0.2`。命令先显示安装目录、占用空间、全局默认状态和已知项目引用，再询问确认。非交互脚本需要显式传入 `--yes`。

- 全局默认版本不能直接卸载。请先执行 [`cart unuse -g <工具>`](#cart-unuse) 或切换到其他版本。
- Cart 会检查当前目录及上级目录、我的项目和后台缓存中的项目配置。发现引用、读不到配置或项目列表不完整时，确认前会显示详情。
- 卸载清理该版本的安装目录和安装备份。项目 `cart.toml`、其他版本、下载缓存和 `tools.toml` 均保留。
- 如果版本目录被占用而无法移动，原目录会保留，关闭占用程序后可重试。若版本已移出但仍有文件待清理，命令返回成功并列出残留路径。关闭占用程序后，在重新安装前运行同一卸载命令即可重试清理。若只剩已完成接管的旧备份，也可用同一卸载命令清理。
- 成功后刷新后台缓存；已激活的 PowerShell 会自动刷新当前会话，如提示未同步可执行 [`cart refresh`](#cart-refresh)。

### cart use

```text
cart use <工具>@<版本>
cart use -g <工具>@<版本> [--allow-env-overwrite]
```

#### 写入当前项目

在希望生效的目录执行。Cart 从已安装的版本中选择匹配项，将精确版本写入或更新当前目录的 `cart.toml`。即使上级目录已有配置，也只改当前目录。

```powershell
cart use java@21
cart use node@22
cart list
```

找不到匹配的内置版本时，交互终端会优先查发布缓存，列出可下载的精确版本，询问是否安装并启用。取消或安装失败会保留原选择。脚本中请先执行 `cart install <工具>@<版本>`。自定义工具必须已在本机安装。

#### 设置当前 Windows 用户的默认版本

`-g` 可以放在工具参数前或后，例如 `cart use -g java@21` 与 `cart use java@21 -g` 等效。

```powershell
cart use -g java@21
cart use node@22 -g
```

Cart 将入口所在目录放在用户 `Path` 前面，并将 `home_env` 指定的变量指向版本根目录。Java 会同时设置 `JAVA_HOME` 和 `JDK_HOME`。再次切换同一工具时会替换之前添加的目录。该操作只写当前账户，无需管理员权限，不依赖项目配置。

首次覆盖已有用户变量或从其他工具接管变量时，交互终端会列出变更并询问。非交互调用默认停止。确认允许覆盖后，可以显式传入仅用于全局设置的 `--allow-env-overwrite`。

```powershell
cart use -g maven@3.9.9 --allow-env-overwrite
```

全局设置保存后，重新打开终端或 IDE。系统级 `Path` 中的同名程序可能排在用户目录之前，详见[常见问题](#常见问题)。

### cart unuse

```text
cart unuse [-g] <工具>
```

```powershell
cart unuse java
cart unuse -g node
```

- 仅传工具标识，不带 `@版本`。默认只删除当前目录 `cart.toml` 中的对应条目。若选择来自父目录，请到声明它的目录操作。当前目录未选择时会提示并正常结束。
- `-g` 可放在工具标识前后，撤销当前账户的全局默认。Cart 移除自己添加的相关 `Path` 项。对于仍由 Cart 管理的变量，优先恢复仍有效的上一款工具，再恢复接管前记录的原值和注册表类型，原本不存在的变量会删除。手动修改或删除的值会保留。旧记录未保存的外部值无法恢复。
- 两种操作都保留本机工具文件。已激活的 PowerShell 会立即重新应用项目选择。全局撤销后请重新打开终端或 IDE。

### cart exec

```text
cart exec [<工具>@<版本>] -- <程序> [参数...]
```

为一次命令及其子进程准备环境。`--` 用于分隔 Cart 的参数和要执行的程序，后面的参数传给该程序。执行后，当前终端、项目配置和全局选择保持原样。

```powershell
cart exec -- java -version
cart exec -- .\mvnw.cmd -version
cart exec java@25 -- java -version
cart exec node@22 -- node --version
cart exec go@1.24 -- go version
```

省略工具时，Cart 加载当前和上级目录按工具合并后的全部项目选择。整条目录链都没有选择时，子进程继承调用者环境。显式指定时最多传一个 `工具@版本`，只额外应用该工具的本机版本，不会自动安装。需要 Maven 和 Java 一起生效时，先在项目中选择这两项，再用 `cart exec -- mvn.cmd -version`。

程序可以是原生可执行文件，也可以是明确写出扩展名的 `.cmd` 或 `.bat` 文件。命令成功启动后，Cart 返回子进程的退出码。

### cart doctor

```text
cart doctor [<工具>@<版本>]
```

```powershell
cart doctor
cart doctor java@21.0.2
cart doctor maven@3.9.9
```

无参数时检查当前项目及继承的工具。没有项目选择时，请用 `cart list` 找到已安装的精确版本，再指定 `工具@版本`。例如 `cart doctor java@21` 查找目录 `java\21`，不会自动选取 `21.0.2`。

检查 Maven 或 Gradle 时会使用当前项目选定的 Java 版本，包括从上级目录继承的版本。

诊断会启动工具，使用规则中的版本检查参数，比较目录名与程序报告的版本。缺少入口、无法识别版本或版本不一致会使诊断失败。内置工具有原始 ZIP 摘要记录时，还会尝试与官方发布信息核对，可能访问网络。Java 只对照 Eclipse Temurin。摘要警告独立于本地版本检查结果。

### cart init pwsh

```text
cart init pwsh [--daemon]
```

生成 PowerShell 7.2+ 激活脚本。安装器已配置自动切换时，重新打开 PowerShell 即可。手动使用时，确保 `cart.exe` 在 `Path` 中，`CART_INSTALL_ROOT` 指向已有的工具目录，然后在当前终端执行下列两种方式之一。

```powershell
# 仅使用当前会话的缓存
cart.exe init pwsh | Out-String | Invoke-Expression
```

```powershell
# 按需启动后台，在同一 Windows 登录会话的多个终端间共享缓存
cart.exe init pwsh --daemon | Out-String | Invoke-Expression
```

激活后，切换目录会更新 `Path` 和工具声明的变量。离开配置生效的目录时，Cart 移除自己加入的路径，恢复原有变量。项目级 `cart use`、`cart unuse` 以及成功的 `cart install`、`cart import`、`cart uninstall` 也会刷新当前会话。直接运行 `cart.exe` 会绕过负责刷新父会话的 PowerShell 函数。

手动部署时可以预生成脚本。以下示例假设 `D:\tools\cart` 已存在，且作为工具目录使用。

```powershell
cart.exe init pwsh --daemon | Set-Content -Encoding utf8 'D:\tools\cart\activate.ps1'
```

把下面两行加入 `$PROFILE`，路径换成本机位置。移动或更新 `cart.exe` 后重新生成脚本。

```powershell
$env:CART_INSTALL_ROOT = 'D:\tools\cart'
. 'D:\tools\cart\activate.ps1'
```

后台通过命名管道提供服务，关闭终端后可继续运行。切换目录时先查会话缓存。需要查询后台时，同一次目录切换中的请求共用 100 ms 超时上限。激活和 `cart refresh` 的超时上限为 500 ms。若提示环境未完整应用，进入目标目录后执行 `cart refresh` 再检查。

### cart refresh

```powershell
cart refresh
```

修改 `tools.toml`、手动增加工具、在原目录切换 Git 分支或通过桌面修改项目版本后使用。CLI 会同步自定义启动器。在已激活的 PowerShell 中，`cart refresh` 还会重新读取工具清单和项目配置，更新当前会话。要刷新官方发布列表，请使用 `cart list <工具> --remote`。

### 脚本调用

常规 CLI 命令成功返回 `0`，参数无效或操作失败返回 `1`。`exec` 和工具启动器会传回子进程退出码。已存在而跳过、拒绝覆盖已有安装也可能正常结束。需要确认版本时请检查 `cart list <工具> --plain` 或运行 `cart doctor <工具>@<精确版本>`。

CLI 在标准输入和标准错误都连接到终端时才会交互询问。确认提示接受 `y` 或 `yes`，直接回车表示拒绝。脚本可按以下顺序准备已有项目，只在安装成功后启动命令。

```powershell
cart install
if ($LASTEXITCODE -eq 0) {
    cart exec -- java -version
}
```

<details>
<summary>集成维护用的内部参数</summary>

下列入口由 PowerShell、桌面程序和安装器调用，协议可随版本变化。日常操作使用上面的公开命令。

| `cart.exe` 参数 | 用途 |
| --- | --- |
| `--inventory` | 以 JSON 输出本地工具清单。 |
| `--read-project <文件>` | 以 JSON 输出单个项目文件中的工具选择。 |
| `--use-tool <工具>@<版本>`、`--unuse-tool <工具>` | 供 PowerShell 更新项目配置，返回十六进制编码的 JSON。 |
| `--launch`、`--serve` | 启动后台进程、运行命名管道服务。 |
| `--stop-installed-daemon`、`--stop-installed-daemon <程序绝对路径> <语言>` | 停止当前登录会话内属于指定安装的后台。 |
| `--upgrade-shims`、`--remove-shims` | 安装器更新或清理受管的自定义启动器。 |
| `--gui-install-worker-v1` | 供桌面程序通过标准流发送安装任务、处理进度和确认。 |

</details>

## 桌面操作

从开始菜单打开 **Cart**，或在终端运行 `cart-gui.exe`。要直接管理某个目录，可以把路径传给 `--project`。例如在项目根目录运行以下命令会打开「项目」页，并把该目录加入「我的项目」。

```powershell
cart-gui.exe --project .
```

在 **设置 → 语言** 中选择 **简体中文** 或 **English**，可以同时切换桌面界面和后续 `cart` 命令的提示语言。重新打开 PowerShell 后，自动切换版本时的提示也会跟随该设置。

### 安装或导入内置工具

1. 在「工具」页点右上角的 **安装版本**，选择要安装的内置工具。也可以打开卡片，切到 **版本库**。工具首页优先显示已安装项，向下滚动查看更多工具。按 `Ctrl+K` 可从任意页面搜索，支持工具名称、别名和已安装的版本号，按回车打开第一项。
2. 首次使用或想查看最新版本时点 **刷新版本库**。平时打开列表和搜索只读本机缓存，不会自动联网刷新。CLI 的 `cart list <工具> --remote` 也能更新这份缓存。
3. 在搜索框输入 `21` 查看以 `21` 开头的版本。要找某个具体版本，输入完整版本号并打开 **精确匹配**。
4. 将鼠标移到版本行，点 **安装**。核对版本和安装路径，展开 **查看安装包及校验值** 可查看包信息。若摘要显示待获取，Cart 会在确认后查询。点 **确认安装**，完成后切到 **已安装** 查看。
5. 要替换已有版本，选择 **重新安装**，核对目标后再次确认覆盖。任务在提交前可以取消，进入提交阶段后请等待结束。

![Java 版本库按 21 搜索，列表中已安装的版本带有绿色标记](screenshots/java-catalog.png)

要使用本机已有的压缩包，在内置工具详情页点 **导入安装包**，选择文件并填写精确版本。若有可信的 SHA-256 或 SHA-512，可粘贴到校验框。需要替换现有安装时勾选「同版本已安装时重新安装」，点 **导入**。包内目录要求与 [`cart import`](#cart-import) 相同。

工具仍使用旧自定义规则时，**导入安装包** 会请求确认接管。要继续按旧规则添加版本，请用 **导入目录**。

### 设置和撤销全局默认版本

1. 在「工具」页，点击卡片上的 **选择默认版本** 或当前版本号，选择已安装的版本。也可以进入 **已安装**，将鼠标移到目标版本行，点击 **设为默认**。点击行内版本号可查看安装目录和实际入口。
2. 对照当前版本、目标版本和将要变更的用户环境变量，点 **确认设置**。例如下图中的 Java 会调整 `Path`、`JAVA_HOME` 和 `JDK_HOME`。
3. 重新打开终端或 IDE。要移除默认值，在 **已安装** 中找到标有「全局默认」的版本，点 **撤销全局** → **确认撤销**。恢复规则与 [`cart unuse -g`](#cart-unuse) 相同。

![将 Java 设为全局默认版本前，Cart 列出版本变化和将更新的三个环境变量](screenshots/global-preview.png)

### 卸载本机工具版本

1. 打开工具或自定义工具的 **已安装** 列表，点击目标版本行查看安装详情。
2. 点 **卸载版本**。确认页会显示安装目录、占用空间、全局默认状态、已知项目引用和无法确认的项目。
3. 核对后点 **确认卸载**。全局默认版本需要先在详情页点 **撤销全局**，或把默认版本切换到其他版本。
4. 卸载会移除这个版本的安装目录和安装备份，项目配置会保留。若卸载后显示有残留文件，请关闭占用程序，在重新安装前用 `cart uninstall <工具>@<版本>` 重试清理。

### 为项目选择版本

1. 打开「项目」，点击顶部项目名 → **添加项目**。可粘贴绝对路径，或在目录树中展开文件夹，选中后点 **选择此目录**。以后可在同一处的「我的项目」中切换目录。列表中的 **移除** 只取消收藏，保留磁盘上的项目和配置。
2. 查看各行的版本、来源和安装状态。**当前目录** 表示本目录有声明，**上级目录** 表示继承，**全局默认** 来自当前 Windows 用户的选择。
3. 点版本下拉框，选另一个已安装的版本。选择后立即保存到当前目录的 `cart.toml`。如果版本尚未安装，内置工具可点 **安装其他版本**，安装完成后返回项目页再选择。
4. 如果想保留当前继承的版本，选择 **固定到当前目录**。要恢复继承，选择 **取消当前目录设置** → **确认撤销**。需要修改上级配置时，先点 **打开上级目录**，核对顶部路径后再改。

![项目中的 Node.js 继承自上级目录，展开版本菜单可以固定到当前目录或打开上级目录](screenshots/project-inheritance.png)

### 补齐项目缺少的版本

打开已有 `cart.toml` 的目录。顶部提示条列出当前目录需要处理的版本，可以点单行的 **安装**，也可以点 **一键安装**，核对配置文件和安装清单后点 **确认安装**。

![项目 api 缺少 Java 21.0.8 和 Go 1.24.2，两项可分别安装或一键安装](screenshots/project-install.png)

- 桌面安装计划依赖本机版本库。如果提示找不到精确版本，先到相应工具的 **版本库** 点 **刷新版本库**，再返回项目重试。已有 ZIP 时可以直接导入。
- **一键安装** 按顺序处理当前目录缺少的内置工具。若中途停止，已完成的版本会保留。继承的版本缺失时，点 **前往上级**，在声明它的目录处理。
- 自定义工具需要手动导入。按行内提示先 **添加工具** 或直接 **导入版本**，版本号应与项目要求一致。导入不会改写项目配置。

### 快捷启动项目

在项目页点右上角的 **打开方式**，选择应用即可启动。下拉列表只显示可用的应用。Cart 会记住每个项目上次成功启动的应用，下次点击 **用 … 打开** 即可重新打开，点右侧箭头可以切换应用。

- 选择 **终端** 会在当前项目目录中打开终端并加载项目环境。Cart 优先使用 Windows Terminal 中的 PowerShell 7.2+。只有 Windows Terminal 时使用其默认配置，只有 PowerShell 7.2+ 时打开独立会话。命令行也可以运行 `cart open terminal`。
- 预设应用还包括文件资源管理器、IntelliJ IDEA、IntelliJ IDEA OSS、VS Code、PyCharm、GoLand、Codex App、OpenCode Desktop、Claude Desktop 和 Antigravity。Cart 会读取 Windows 安装记录来查找 JetBrains IDE，包括 Toolbox 安装到自定义目录的版本。安装应用后可点 **重新检测**。
- 只安装 Claude Code 命令行工具时，列表中不会出现 Claude Desktop。要直接打开项目，还需要支持 `--desktop` 的 Claude Code 和可用账户。标注 **仅启动应用** 的程序需要在启动后自行选择项目目录。

鼠标悬停在应用上，点 **配置** 即可在 Cart 内置选择器中选择并保存 `.exe` 路径。预设应用可在同一位置 **恢复自动检测**。点击应用右侧的 **×** 并确认移除后，预设应用会隐藏，可在下拉列表底部点 **恢复预设** 找回。移除自定义应用只会删除 Cart 中的快捷方式，磁盘上的程序会保留。

点击 **添加应用**，填写名称、程序路径及启动参数。参数中的 `{project}` 表示项目路径，`{name}` 表示目录名。悬停后点 **编辑** 可修改自定义应用的名称和参数。
Cart 直接启动 IDE 和自定义应用时，会自动传入项目环境变量。通过系统协议打开应用或复用已有进程时，应用可能沿用原来的环境。

### 添加自定义工具

以内部维护的 Maven 发行包为例，先解压，再为它使用独立标识 `maven-company`。假设入口为 `D:\packages\apache-maven-3.9.9\bin\mvn.cmd`。

1. 在「工具」页切到 **自定义**，点 **添加工具**，填写工具标识 `maven-company`、显示名称 `Maven` 和入口文件 `bin/mvn.cmd`。入口使用相对于版本根目录的路径。
2. 打开 **高级设置**，保留检查参数 `--version`，点 **添加环境变量**，输入 `MAVEN_HOME`，再点 **保存工具**。脚本入口通过 `Path`、PowerShell 集成或 `cart exec` 运行。只有 `.exe` 入口能勾选 **创建命令启动器**。
3. 打开 Maven 卡片，点 **导入版本**。选择直接包含 `bin` 的 `D:\packages\apache-maven-3.9.9`，核对版本号 `3.9.9`、入口和复制目标，点 **导入版本**。Cart 将目录复制到 `CART_INSTALL_ROOT\maven-company\3.9.9`，保留源目录。添加规则和导入目录均不会运行 Maven。
4. 在「项目」页为 Java 和自定义的 Maven 各选一个版本。回到该项目的终端，运行 `cart exec -- mvn.cmd -version`，检查 Maven 版本和它实际使用的 Java。

![添加自定义工具时填写 Maven 的标识、显示名称和相对入口 bin/mvn.cmd](screenshots/maven.png)

源目录不能与目标、暂存或备份目录重叠，也不能包含符号链接或目录联接。替换同版本需要确认。若替换失败且未能还原，请保留错误信息中指出的备份目录。

卡片上的 **⋯** 菜单可以编辑工具、打开工具目录或移除工具。更改入口会影响该工具的全部版本，保存前请检查受影响的条目。移除前先撤销全局默认。移除规则后，已安装的文件与项目引用保留，重新添加相同标识和入口即可再次发现它们。

### 自定义工具规则

也可以直接编辑 `CART_INSTALL_ROOT\tools.toml`，或在「工具」页切到 **自定义**，在右上角点 **⋯** → **高级配置 · tools.toml** → **验证并保存**。下例为 Maven 配置脚本入口，为 PHP 创建 `php.exe` 启动器。

```toml
[tools.maven-company]
display_name = "Maven"
icon = "maven"
exe = "bin/mvn.cmd"
version_args = ["--version"]
home_env = ["MAVEN_HOME"]
shim = false

[tools.php]
exe = "php.exe"
shim = true
```

| 字段 | 规则 |
| --- | --- |
| `exe` | 必填。指向版本目录内的 `.exe`、`.cmd` 或 `.bat`。启用版本时，入口所在目录会加入 `Path`。 |
| `display_name` | 默认显示工具标识。 |
| `icon` | 默认按标识选择徽标或生成字母图标。可使用内置名称或桌面生成的 `local:` 引用。导入 PNG / ICO 时，大小上限为 5 MiB，尺寸上限为 4096 × 4096，副本保存在 `.cart-icons`。 |
| `version_args` | 诊断时传给入口的参数列表，默认 `["--version"]`。设置为 `[]` 时仍会启动入口，但不传参数。 |
| `home_env` | 默认 `[]`。每个变量指向版本根目录。名称不能重复，不能使用 `Path`、`CART_INSTALL_ROOT` 或 `CART_SHIM_CHAIN`。 |
| `shim` | 默认 `false`。设为 `true` 时，使用 `.exe` 入口文件名创建启动器。 |

工具标识以英文字母或数字开头，其余字符可用英文字母、数字、`.`、`_`、`+`、`-`，不能以点结尾。标识统一按小写处理，不能重复、覆盖内置标识或使用 `tools.toml` 和 Windows 保留设备名。标识中含点或加号时，在 TOML 中加引号，例如 `[tools."my.tool"]`。

手动编辑规则后运行 `cart refresh`，或在「工具」页切到 **自定义**，在右上角点 **⋯** → **同步命令启动器**。若提示名称冲突，请检查是否与内置命令、另一条规则或已有文件重名。单条规则错误时可继续使用其他有效规则。整个文件语法错误时仍可使用内置工具。

### 自动切换与项目诊断

- 在「设置」中分别调整 **PowerShell 自动切换** 和 **后台加速**，然后重新打开 PowerShell。后台按需启动，在同一 Windows 登录会话内共享缓存。关闭后台后桌面仍可直接读取本机工具。
- 如果开关不可用，点击 **查看详情**，检查程序位置、PowerShell 版本、脚本策略和配置归属。桌面程序只能管理可确认属于当前安装的配置块。安装脚本被改动时，可重新运行安装程序修复。
- 在「项目」选择要检查的目录，再到「设置」点 **项目诊断**。诊断会运行 [`cart doctor`](#cart-doctor)，检查该目录及上级目录选定的工具。
- 启用 PowerShell 集成后，输入 `cart` 并按 Tab 可补全命令、参数和工具。版本候选来自本机安装和版本库缓存，补全时不联网。

### 检查 Cart 更新

Cart 会从 GitHub Releases 检查最新正式版本。交互式命令行和桌面端都可以提示新版并给出发布页链接。也可以在设置中点击 **检查更新**，或运行 `cart update --check`。桌面设置可关闭自动检查。

## 常见问题

**为什么 `cart list` 选对了，直接输入 `java` 却还是别的版本？**

```powershell
cart list java --details
where.exe java
cart exec -- java -version
```

第一条查看 Cart 选中了什么，第二条查看 `Path` 中有哪些候选程序，第三条用项目环境实际运行 Java。Windows 系统级 `Path` 可能先命中其他 JDK，用户全局工具目录也可能排在启动器之前。检查搜索顺序，或在 PowerShell 7.2+ 启用自动切换。如果刚改过用户全局设置，请完整退出并重新打开终端或 IDE。

**为什么改了项目配置，当前终端还没切换？**

在原目录手动编辑文件、切换分支或从桌面选版本后，在已激活的 PowerShell 中运行 `cart refresh`。如果策略禁止加载 `$PROFILE` 且 PowerShell 支持完整语言模式，可从开始菜单打开安装器提供的 **Cart PowerShell**，或[手动激活](#cart-init-pwsh)。

**为什么项目页能看到版本，`cart install` 仍然提示没有配置？**

项目页还显示上级目录和全局默认值。`cart install` 只处理当前目录的 `cart.toml`。用 `cart list` 找到配置来源，进入相应目录后再执行。

**如何离线准备一台新机器？**

带上项目的 `cart.toml`、内置工具的原始 ZIP 和自定义工具的解压目录。先按项目要求的精确版本执行 [`cart import`](#cart-import)，再补上自定义规则和目录。仅有版本库列表无法还原安装包。最后用 `cart list` 检查选择，用 `cart doctor` 核对本机程序版本。

[返回命令行参考](#命令行参考) · [返回桌面操作](#桌面操作) · [返回首页](../README.md)
