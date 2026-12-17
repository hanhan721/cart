# cart

Cart 在 Windows x64 上管理 Java、Node.js、Go、Python 和自定义工具版本。可以使用桌面应用或命令行，也可以在 PowerShell 7.2+ 中按项目自动切换版本。

## 安装

运行 `cart-<版本>-windows-x64-setup.exe`，选择程序目录和工具目录。两者默认分别为 `%LOCALAPPDATA%\Programs\cart` 和 `%LOCALAPPDATA%\cart\data`。安装器会将程序目录加入当前用户的 `Path`，并把工具目录设为 `CART_INSTALL_ROOT`。请重新打开终端或 IDE，使它获得新的用户环境。

从开始菜单打开 **Cart**，或直接运行程序目录中的 `cart-gui.exe`。`cart.exe` 和桌面应用共用 `CART_INSTALL_ROOT`、`tools.toml` 和项目中的 `cart.toml`。可以在「项目」选择目录，或从命令行传入 `cart-gui.exe --project <目录>`。从 CLI 旧版升级会沿用已选的程序和工具目录。重装时，安装器会请求关闭当前安装目录中的 Cart 窗口。如果窗口仍在处理任务，请完成或取消任务、关闭窗口，再重试。卸载前请先关闭 Cart。

首次交互安装默认选中「将工具目录加入 Windows Defender 排除项」。这可以加快该目录中工具的首次启动和文件访问，应用时需要管理员授权。静默安装跳过此操作。

安装器默认勾选 PowerShell 7 自动切换和后台加速。打开桌面应用或首次在 PowerShell 中激活 Cart 时按需启动后台，同一 Windows 用户和登录会话共享缓存。两个设置可在桌面应用和安装器中独立调整。关闭加速后，桌面应用的日常查询回退到与 CLI 相同的本地逻辑，安装继续使用同目录的临时 `cart.exe`。更改终端设置后重新打开 PowerShell。重装会保留选择，静默安装可用 `/CARTDAEMON=0` 或 `/CARTDAEMON=1` 覆盖。

脚本策略阻止加载 profile 时，若 PowerShell 支持完整语言模式，可以从开始菜单打开 **Cart PowerShell** 手动激活。缺少 PowerShell 7.2+ 时，向导提供可复制的 WinGet 命令和[微软官方安装页](https://learn.microsoft.com/powershell/scripting/install/install-powershell-on-windows)。桌面应用只能管理与当前安装匹配、可确认归属的 Cart 配置块。若脚本已手动修改、归属记录不完整，或 profile 受到策略保护，设置会说明原因。

安装器会在 Cart 程序目录安装 `java.exe`、`go.exe`、`python.exe` 和 `node.exe` 启动器（shim）。重新打开 CMD 或 PowerShell 后，如果 `PATH` 优先找到 Cart 的启动器，直接输入工具命令就会使用当前项目选定的版本，无需加载 PowerShell 配置。可以用 `where.exe go` 等命令查看候选路径。重装沿用已选目录。

交互式 CMD 和旧版 PowerShell 默认会在启动时显示提示，说明 PowerShell 7.2+ 支持切目录自动换版本和可选的后台加速。CMD 使用 `/d` 启动时会跳过提示。旧版 PowerShell 的执行策略须允许加载用户配置文件，调整策略后可重新运行安装器以补写配置。静默安装可用 `/CARTSTARTUPNOTICE=0` 关闭当次安装的提示。

在安装向导中选择简体中文后，Cart 命令、工具启动器和 PowerShell 集成会使用中文提示。选择 English 后使用英文。安装器会在覆盖文件前自动停止当前登录会话中属于该安装的旧后台，包括早期版本手动启动的后台。

从 Windows 的「已安装的应用」或程序目录中的 `unins000.exe` 启动卸载。卸载移除桌面应用、CLI 和安装器创建的快捷方式。卸载时可以分别选择移除安装器添加的用户 `PATH` 项、恢复安装前的 `CART_INSTALL_ROOT`，以及删除安装时用 `/LOG` 生成并记录的临时日志。可用选项默认勾选，静默卸载采用相同默认值。工具文件、下载缓存、`tools.toml`、项目配置和用 `/LOG=路径` 保存的日志会保留。

## 使用

桌面应用的「官方版本」默认只读工具目录中的共享磁盘缓存，切换工具、打开列表和搜索均可离线使用。需要查询最新发布列表时，点「刷新官方版本」或运行 `cart list <工具> --remote`。已有经过校验的 ZIP 时，可从缓存离线安装，也可从本机导入 ZIP。在「自定义」页的「⋯」菜单中可以编辑并验证 `tools.toml`、同步自定义启动器。设置页可用 `cart doctor` 诊断「项目」页所选目录及其继承版本。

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

首次覆盖已有用户变量，或从另一款工具接管变量时，先检查将要替换的值。桌面应用在全局确认窗口中列出变更，交互式 CLI 会询问。非交互命令默认停止，确认允许覆盖后可运行 `cart use -g maven@3.9.9 --allow-env-overwrite`。此参数只适用于全局设置。同一工具正常切换版本无需再次授权。

`cart unuse -g <tool>` 撤销该工具的全局默认。变量仍为 Cart 写入的值时，先恢复仍有效的上一款工具，最后恢复接管前的原值和注册表类型，原先不存在的变量会删除。手动更改或删除会保留。Cart 只还原相关的用户 `Path` 项，保留后来添加的其他目录。归属记录损坏时会停止更新，请检查提示。旧记录无法还原未曾保存的外部原值。

重新打开 Windows Terminal 或 IDE 以加载更新后的环境。已激活 Cart 的 PowerShell 仍会优先应用项目配置。`cart use -g` 保存成功后会检查系统级是否也定义了工具的 `home_env` 变量或 `Path`。如果有同名变量，Cart 会提示新生成的用户环境采用用户值。如果系统级也定义了 `Path`，Cart 会提示系统段排在用户段之前，系统路径中的同名程序可能优先运行。警告不影响已保存的全局选择，系统配置由用户自行处理。

### 自定义工具

「工具」页固定显示 Java、Node.js、Go 和 Python。在「自定义」页管理其他工具。以 Maven 为例，先把可信的发行包解压到本机。

1. 选择「添加工具」，输入标识 `maven` 和入口文件 `bin/mvn.cmd`。可修改显示名称、图标，在「高级设置」添加 `MAVEN_HOME`。
2. 保存后打开卡片，选择「导入版本」。选中直接包含 `bin` 的目录，核对版本号（如 `3.9.9`）、入口和目标。Cart 会复制到 `CART_INSTALL_ROOT\maven\3.9.9`，保留源目录。目录不能重叠，不能含链接或目录联接。添加和导入均不会运行工具。
3. 同版本替换需要再次确认。复制期间可取消，提交阶段不可中断。落位失败时 Cart 尝试还原旧版本，若恢复失败，请保留错误详情中的备份目录。
4. 点击卡片中的版本切换全局默认，或在「项目」里选择项目版本。项目要求的自定义版本缺失时可直接导入，未配置工具可先添加。批量补齐时会列出须手动导入的条目。导入不会改写项目的版本要求。
5. 卡片「⋯」可编辑工具、打开目录或移除配置。移除前请先撤销全局默认。移除后保留所有安装文件和项目引用，重新添加相同标识可再次发现这些版本。

在「自定义 → ⋯ → 高级配置」也可编辑安装根目录的 `tools.toml`。每个标识对应一条规则，所有版本共享。

```toml
[tools.maven]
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

| 字段 | 含义 |
| --- | --- |
| `exe` | 必填。相对于版本目录的 `.exe`、`.cmd` 或 `.bat`，所在目录加入 `Path`。 |
| `display_name` | 默认使用工具标识。 |
| `icon` | 默认按标识匹配内置徽标或自动生成字母图标。可选内置名称或由桌面应用生成的 `local:` 引用。上传 PNG / ICO 最大 5 MiB、4096 × 4096，副本保存在 `.cart-icons`。 |
| `version_args` | 手动诊断使用的参数列表，默认 `["--version"]`，可设为 `[]`。 |
| `home_env` | 默认 `[]`。每个变量指向版本根目录，不允许 `Path`、`CART_INSTALL_ROOT` 等保留名称。 |
| `shim` | 默认 `false`。仅 `.exe` 可以生成启动器，脚本通过 `Path`、PowerShell 项目自动切换或 `cart exec` 使用。 |

标识按小写处理，不可重复，也不能覆盖内置工具。版本号限一至四段数字。规则冲突时其他有效工具仍可用，整个文件语法错误时仍可使用内置规则。可在异常详情中打开高级配置修正或删除错误条目。若已有同名命令，检查提示中的实际路径和搜索顺序。

启用启动器后，Cart 按入口文件名同步命令（如 `php.exe`）。内置程序名、重复启动器及外部文件受保护。手动编辑文件后运行 `cart refresh`，或在「自定义」页选择「同步命令启动器」。已打开的 PowerShell 会话可运行 `cart refresh` 重载配置。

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

安装 Inno Setup 6.5 或更新版本后，在仓库根目录用 `pwsh -NoProfile -File installer/build.ps1` 构建安装包。可用 `-Iscc <路径>` 指定编译器。正式构建的两份程序位于 `target/installer-build/x86_64-pc-windows-gnu/release/`，安装包位于 `target/installer/`。[原型截图](docs/design/cart-gui-review/README.md)保留供历史评审参考。

在一次性标准 Windows 用户中执行以下安装验收。`-ExpectedUserSid` 填写该隔离账户预先记录的 SID，`-Work` 必须尚未创建。提供 `-PreviousSetup` 可覆盖 CLI-only 旧包升级。脚本会安装、重装和卸载，也会写入该账户的测试 profile 和注册表。

```powershell
pwsh -NoProfile -File tests/installer.ps1 `
  -Setup target/installer/cart-0.1.0-windows-x64-setup.exe `
  -PreviousSetup <CLI-only-旧安装包> `
  -Work target/installer-smoke -JdkFixtures target/cart-fixtures `
  -ExpectedUserSid <隔离账户的SID> -TempRoot "$env:LOCALAPPDATA\Temp"
```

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
