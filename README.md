# cart

cart 在 Windows 的 PowerShell 7.2+ 会话内，按当前项目的配置切换本机工具版本。内置 Java、Node.js、Go 和 Python 规则，也支持在本机添加其他工具。

## 安装

运行 `cart-<版本>-windows-x64-setup.exe`，选择程序目录和工具目录。两者默认分别为 `%LOCALAPPDATA%\Programs\cart` 和 `%LOCALAPPDATA%\cart\data`。安装器会将程序目录加入当前用户的 `Path`，并把工具目录设为 `CART_INSTALL_ROOT`。从开始菜单打开 **Cart**，或双击程序目录中的 `cart-gui.exe`。继续使用 CLI 时，请重新打开终端或 IDE，使它获得新的用户环境。

首次交互安装默认选中「将工具目录加入 Windows Defender 排除项」。这可以加快该目录中工具的首次启动和文件访问，应用时需要管理员授权。静默安装跳过此操作。

安装器默认勾选 PowerShell 7 自动切换和后台加速。首次在 PowerShell 中激活 Cart 时启动后台，此后同一 Windows 用户和登录会话中的终端共享缓存。可在安装时取消勾选后台加速，继续使用每个终端自己的缓存。重装会保留选择，静默安装可用 `/CARTDAEMON=0` 或 `/CARTDAEMON=1` 覆盖。

遇到脚本策略限制时，可以从开始菜单打开 **Cart PowerShell**。缺少 PowerShell 7.2+ 时，向导提供可复制的 WinGet 命令和[微软官方安装页](https://learn.microsoft.com/powershell/scripting/install/install-powershell-on-windows)。更新后重新运行同一个 Setup 即可配置自动切换。

安装器会在 Cart 程序目录安装 `java.exe`、`go.exe`、`python.exe` 和 `node.exe` 启动器（shim）。重新打开 CMD 或 PowerShell 后，如果 `PATH` 优先找到 Cart 的启动器，直接输入工具命令就会使用当前项目选定的版本，无需加载 PowerShell 配置。可以用 `where.exe go` 等命令查看候选路径。重装沿用已选目录。

交互式 CMD 和旧版 PowerShell 默认会在启动时显示提示，说明 PowerShell 7.2+ 支持切目录自动换版本和可选的后台加速。CMD 使用 `/d` 启动时会跳过提示。旧版 PowerShell 的执行策略须允许加载用户配置文件，调整策略后可重新运行安装器以补写配置。静默安装可用 `/CARTSTARTUPNOTICE=0` 关闭当次安装的提示。

在安装向导中选择简体中文后，Cart 命令、工具启动器和 PowerShell 集成会使用中文提示。选择 English 后使用英文。安装器会在覆盖文件前自动停止当前登录会话中属于该安装的旧后台，包括早期版本手动启动的后台。

从 Windows 的「已安装的应用」或程序目录中的 `unins000.exe` 启动卸载。卸载时可以分别选择移除安装器添加的用户 `PATH` 项、恢复安装前的 `CART_INSTALL_ROOT`，以及删除安装时用 `/LOG` 生成并记录的临时日志。可用选项默认勾选，静默卸载采用相同默认值。用 `/LOG=路径` 保存的诊断日志、JDK 和项目配置会保留。cart 守护进程的缓存存放在内存中。

## 桌面程序

**本机工具**是默认首页，显示本机安装、账户全局版本和可用状态。单击选中工具，点击行尾「详情」、双击或按 Enter 打开详情。详情页可查询或安装官方版本、用 ZIP 离线导入、重新安装、诊断或更改全局选择。重新打开终端和 IDE 后加载新的全局选择。脚本输出和后台项目引用明细可通过 CLI 的 `cart list --plain` 和 `cart list -g` 查看。

**项目**页打开一个目录，显示各工具的生效版本和来源。保存和撤销只修改当前目录的 `cart.toml`。「补齐当前目录」只安装该文件列出的精确版本。继承自父目录的缺失版本可从工具详情安装。

**设置**页管理 PowerShell 自动切换和后台加速，并提供工具规则、安装信息和操作日志。自动切换在新开的 PowerShell 终端中生效。关闭后台加速会立即停止当前登录会话中此安装的后台。设置会供重装沿用。编辑 `tools.toml` 后可刷新工具启动器。安装升级和卸载前请关闭 Cart 桌面窗口。

桌面程序使用系统 Win32 控件和文件对话框，支持 Windows 10 1703 及更新版本与 Windows 11 的 x64 环境，无需额外的桌面运行时。PowerShell 自动切换需要 PowerShell 7.2 或更新版本。

## 使用

在 Windows x64 上，Cart 可以安装 Eclipse Temurin JDK、Go 官方工具链、Node.js 官方发行版和 Python.org 的标准 CPython。安装时会先显示官方 ZIP 下载链接和 SHA-256，下载后校验再解压。

```powershell
cart list java --remote
cart list java@21 --remote
cart list node@22 --remote
cart install java@21
cart install go@1.24.2
cart install python@3.13.13
cart use java@21
```

带有 `cart.toml` 的项目可以在配置文件所在目录运行 `cart install`。它只读取当前目录的配置，按文件中的精确版本安装缺失的内置工具，并显示使用的本地版本和实际下载的版本。自定义工具可以复用本地安装，缺失时会提示手动安装。全部成功后，已激活 Cart 的 PowerShell 会刷新当前会话，并列出应用的 `PATH` 目录和 `JAVA_HOME` 等变量。

`cart install java@21` 和 `cart install go@1.24` 都会先查官方发布列表，再按一段或两段的版本前缀选择最新可安装版本。如果该系列只发布了 `1.24`，Cart 就安装 `1.24`。查询失败且有缓存时，Cart 在交互终端显示缓存里的精确版本和缓存已有多久，并询问是否继续。三段或更多数字的版本号按精确版本处理，优先使用缓存。要锁定字面上的两段版本，可加 `--exact`，例如 `cart install go@1.20 --exact`。续传和重装提示会在需要时自动加上这个参数。发布缓存长期保留，`cart list <工具> --remote` 会尝试立即刷新。Java 8 的 `install` 接受 `8u382`，安装目录和 `cart use` 使用 `8.0.382`。

下载中断后，可以重跑提示中的续传命令，Cart 会尝试使用 `.cart-downloads\partial` 下的半包。已校验的 ZIP 放在 `.cart-downloads\verified`。如果 Windows 阻止替换正在使用的工具，原安装和完整 ZIP 都会保留，关闭占用程序后用提示中的精确版本命令重试即可。也可以在浏览器下载 ZIP，再运行提示中的导入命令。离线机器可以直接导入 U 盘上的 ZIP，文件名可任意，版本必须显式填写完整数字版本。`--sha256` 可选，提供时 Cart 会在解压前核对。`import` 保留原 ZIP，也接受符合目录布局的其他发行版 JDK。

```powershell
cart import java@21.0.2 'E:\packages\jdk.zip'
cart doctor java@21.0.2
```

安装和导入遇到同版本默认跳过。需要替换时，追加 `--reinstall` 并在交互终端确认。交互式 `cart use` 缺少本地版本时，会询问是否从官方渠道安装并立即启用。取消或安装失败时，原选择会保留。

`cart doctor` 会核对本机版本，并在有原包摘要记录时自动尝试与官方发布信息比对。对 Java，原包摘要只与官方 Eclipse Temurin 的对应版本比较。核验警告不影响本机版本检查。

仍可手动安装 JDK 或其他工具。将解压好的工具放到 `CART_INSTALL_ROOT\<工具>\<版本>`。保留包内的文件布局，版本目录名使用由点分隔的 1 至 4 段数字。

```text
java\21.0.2\bin\java.exe
node\22.14.0\node.exe
go\1.24.2\bin\go.exe
python\3.13.2\python.exe
```

升级时，手动将旧的 JDK 目录改为版本号，例如把 `java\openjdk-21.0.2` 改为 `java\21.0.2`。原有 `cart.toml` 中的精确版本号可以继续使用。

将 `cart.exe` 放到 `Path` 后，在需要自动切换的终端运行：

```powershell
$env:CART_INSTALL_ROOT = 'D:\tools\cart'
cart.exe init pwsh | Out-String | Invoke-Expression
cart list
Set-Location D:\projects\my-app
cart use java@21
cart use node@22
java -version
```

`cart list` 先显示当前位置的选择，按当前项目、父级项目和用户全局分组，再列出其余已安装版本。`cart list java` 只显示 Java。

~~~text
当前位置的选择
  当前项目  D:\projects\my-app\cart.toml
    java@21.0.2
  用户全局
    node@22.14.0

其余已安装
  java  25.0.2
~~~

`cart list -g` 按版本显示本机安装、Windows 用户全局选择和后台缓存中的项目引用。可用 `cart list -g java` 过滤工具。项目引用取自当前后台的内存快照，配置修改或删除后可能暂时保留旧记录。后台不可用时，命令仍显示安装和全局选择，并提示项目引用缓存不可用。

`cart list java --details` 显示完整路径、安装目录、bin 和相关环境变量。重定向时路径也完整保留。设定 `NO_COLOR` 可关闭状态颜色。脚本可以用 `cart list --plain` 获取原有的 `工具@版本<TAB>路径` 两列输出。

对 Java、Go、Node.js 和 Python，`cart use` 按一段或两段的版本前缀选最高的已安装版本，三段或更多数字则精确匹配。缺版本时优先用发布缓存，在确认提示中显示要下载并启用的精确版本。自定义工具继续支持多段版本前缀匹配。`cart use` 将选中的精确版本写入当前目录的 `cart.toml`。

```toml
[tools]
java = { distribution = "openjdk", version = "21.0.2" }
node = { version = "22.14.0" }
```

项目可提交此文件。切目录时，每个工具分别继承最近的配置。离开已配置的目录时，Cart 恢复接管的环境变量并移除自己加入的 `Path` 条目。在原地修改配置、切 Git 分支或增加本机工具后，可以运行 `cart refresh` 立即应用。

`cart unuse <tool>` 撤销当前目录对该工具的选择：只从 `cart.toml` 移除对应条目，工具本身仍安装在 `CART_INSTALL_ROOT`，其他项目可以继续使用。该工具若未在当前目录选用，命令不报错并提示。`cart use` 只写当前目录的 `cart.toml`，如果选择来自上级目录的配置文件，请到对应目录运行 `cart unuse`。在已激活 Cart 的 PowerShell 中，`cart unuse` 会像 `cart use` 一样立即重新应用当前会话的工具环境，无需 `cart refresh` 或切换目录。

### 当前账户的全局版本

`-g` 可以放在工具版本前或后，以下写法等效。

```powershell
cart use -g java@21
cart use java@21 -g
```

这会从本机已安装的版本中选择 Java 21，将 `JAVA_HOME` 和 `JDK_HOME` 写入当前 Windows 用户的环境变量，并把 `java.exe` 所在的 `bin` 目录放到用户 `Path` 的开头。其他工具使用同样的规则，设置其 `home_env` 中声明的变量。再次选择同一工具时，Cart 会替换之前为它加入的 `Path` 项。全局操作只写当前账户，无需管理员权限，也不需要项目配置。

`cart unuse -g <tool>` 撤销当前用户对该工具的全局选择，移除它写入的 `home_env` 变量和用户 `Path` 项，并清除全局选择记录。工具的安装不被删除。操作后重新打开终端或 IDE 以加载更新后的环境。

重新打开 Windows Terminal 或 IDE 以加载更新后的环境。已激活 Cart 的 PowerShell 仍会优先应用项目配置。`cart use -g` 保存成功后会检查系统级是否也定义了工具的 `home_env` 变量或 `Path`。如果有同名变量，Cart 会提示新生成的用户环境采用用户值。如果系统级也定义了 `Path`，Cart 会提示系统段排在用户段之前，系统路径中的同名程序可能优先运行。警告不影响已保存的全局选择，系统配置由用户自行处理。

### 自定义工具

在安装根目录创建 `tools.toml`。下面这条规则适用于 `c++\1.1\bin\c++.exe`。

```toml
[tools."c++"]
exe = 'bin\c++.exe'
version_args = ["--version"]
```

同一工具的所有版本共用一条规则。`exe` 相对于各自的版本根目录，其所在目录会加入 `Path`。`version_args` 可省略，默认使用 `["--version"]`。可选的 `home_env` 是环境变量名列表，启用工具时将这些变量设为版本根目录。自定义同名规则会整条覆盖内置规则。编辑规则后运行 `cart refresh`。

`cart refresh` 会在 Cart 程序目录同步自定义主命令的启动器，普通 CMD 和 PowerShell 都能运行。启动器取 `exe` 的文件名，例如 `llvm` 规则中的 `bin\clang.exe` 会生成 `clang.exe`，用 `cart use llvm@18` 为项目选版本后即可直接运行 `clang`。同一工具的多个版本共用一个启动器。若 Cart 报告同名冲突，可调整自定义规则或处理程序目录中的同名文件，再运行 `cart refresh`。

### 核对实际版本

`cart doctor` 核对当前项目选中的工具。也可以运行 `cart doctor java@21.0.2` 检查精确指定的安装。诊断运行规则指定的可执行文件，并对比程序报告的版本与目录名。例如，把 Java 25 放进 `java\21` 后，`cart list java` 会显示 `java@21`，诊断会报告版本不一致。

## 一次性运行命令

`cart exec` 为一次命令及其子进程设置工具环境。省略版本时使用项目选中的全部工具。整条目录链都没有工具配置时，命令继承调用者的环境。显式指定 `java@25` 时，只应用已安装的最高 25 系列 Java 版本。

```powershell
cart exec -- java --version
cart exec java@25 -- java --version
cart exec node@22 -- node --version
cart exec -- .\mvnw.cmd clean
```

命令可以是原生可执行文件，也可以是显式指定的 `.cmd` 或 `.bat`。`cart exec` 不修改项目配置或当前终端的环境。Maven Wrapper 等程序可以从子进程环境读取 `JAVA_HOME`。

直接运行工具命中 Cart 启动器时，Cart 会从当前目录向上查找该工具的配置。项目未配置此工具时，启动器会使用 `cart use -g` 保存的全局版本，即使当前终端的 `PATH` 仍指向启动器。项目和全局都未选择时，会提示如何列出版本、为项目选择版本或临时运行一次，例如 `cart list go`、`cart use go@1.24.2` 和 `cart exec go@1.24.2 -- go version`。

## 后台加速

安装器会预生成激活脚本，供新终端直接加载。如果手动配置 Cart，可以把脚本保存到稳定的本机路径。

```powershell
cart.exe init pwsh --daemon | Set-Content -Encoding utf8 'D:\tools\cart\activate.ps1'
```

把以下两行加入 PowerShell 的 `$PROFILE`，路径替换成本机位置：

```powershell
$env:CART_INSTALL_ROOT = 'D:\tools\cart'
. 'D:\tools\cart\activate.ps1'
```

后台通过命名管道服务同一登录会话，关闭终端后继续运行。通过安装器升级、关闭后台加速或卸载时，安装器会停止当前登录会话内属于该安装的后台。手动移动程序时，可以先结束旧后台，再重新生成激活脚本。

每次 `cd` 先检查当前会话的配置缓存。缓存未命中时，目录切换等待后台回复的总预算为 20 ms，激活和 `cart refresh` 的后台请求预算为 500 ms。安装器配置的首次激活若无法从后台获取工具清单，会用当前终端自己的缓存。已连接的后台超时或不可用时，Cart 提示本次注入未完成并恢复原环境，目录切换仍成功。执行 `cart refresh` 可以刷新当前项目、工具规则和安装清单。

## 构建和验证

安装 [Rustup](https://rustup.rs/) 并确保 `cargo` 和 `rustc` 在 `PATH` 中。Rustup 会根据仓库根目录的 `rust-toolchain.toml` 选择 Rust 1.100.0 的 Windows x64 GNU 工具链。

安装 Inno Setup 6.5 或更新版本后，在仓库根目录用 `pwsh -NoProfile -File installer/build.ps1` 构建安装包。可用 `-Iscc <路径>` 指定编译器。产物位于 `target/installer/`。

在隔离的 Windows 用户中运行 `pwsh -NoProfile -File tests/installer.ps1 -Setup target/installer/cart-0.1.0-windows-x64-setup.exe -Work target/installer-smoke -JdkFixtures target/cart-fixtures -TempRoot "$env:LOCALAPPDATA\Temp"`，验证普通权限下使用标准临时目录的安装、重装、卸载和终端激活。`-Work` 指定尚未创建的测试目录。

直接用 Cargo 构建和测试时，先在当前终端指定 Windows GNU 工具链自带的链接器。

```powershell
$rustBin = Join-Path (rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $rustBin 'x86_64-w64-mingw32-gcc.exe'
cargo test
cargo build --release
pwsh -NoProfile -File tests/pwsh.ps1 -Cart target/release/cart.exe -InstallRoot target/cart-fixtures
pwsh -NoProfile -File tests/daemon.ps1 -Cart target/release/cart.exe -InstallRoot target/cart-fixtures
```

端到端测试使用 `target/cart-fixtures/java/21.0.1`、`target/cart-fixtures/java/21.0.2` 和 `target/cart-fixtures/java/25.0.2` 中的 OpenJDK。运行后台测试前，请使用没有其他 cart 后台运行的 Windows 登录会话。后台测试支持 `-Measure` 来记录激活、目录切换和内存数据。若要限制测试使用某个 E 核，可传入本机对应的 `-AffinityMask`。
