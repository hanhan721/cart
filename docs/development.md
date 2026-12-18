# 构建与验证 Cart

[返回首页](../README.md) · [使用手册](guide.md)

在 Windows x64 上安装 [Rustup](https://rustup.rs/)，确保 `cargo` 和 `rustc` 在 `Path` 中。Rustup 根据仓库的 [`rust-toolchain.toml`](../rust-toolchain.toml) 选择 Windows x64 GNU 工具链。以下命令在仓库根目录的 PowerShell 7.2+ 中执行。

## 构建安装包

安装 [Inno Setup](https://jrsoftware.org/isinfo.php) 6.5 或更新版本，然后运行仓库的[构建脚本](../installer/build.ps1)。

```powershell
pwsh -NoProfile -File .\installer\build.ps1
```

如果脚本找不到编译器，可追加 `-Iscc 'D:\tools\Inno Setup 6\ISCC.exe'`，替换为实际路径。脚本会设置链接器，构建两个程序和安装辅助工具，并生成安装包。

| 产物 | 路径 |
| --- | --- |
| 命令行和桌面程序 | `target\installer-build\x86_64-pc-windows-gnu\release\cart.exe` 和同目录的 `cart-gui.exe` |
| 安装包 | `target\installer\cart-<版本>-windows-x64-setup.exe` |

运行生成的安装包即可按[安装步骤](guide.md#安装与升级)配置工具目录、启动器和终端集成。

### 发布到 GitHub

安装器从 `Cargo.toml` 读取版本号。发布前同步更新 `Cargo.lock` 中 `cart` 自身的版本，提交要发布的代码，再从该提交构建安装包。以 `1.0.0` 为例，对应的 Git 标签是 `v1.0.0`。

在 [GitHub Releases](https://docs.github.com/zh/repositories/releasing-projects-on-github/managing-releases-in-a-repository) 中选择已推送的标签，或在创建 Release 时为发布提交新建标签。将 `target\installer` 下对应版本的 `setup.exe` 和 SHA-256 校验文件上传为附件。GitHub 自动生成的源码压缩包不包含安装程序。

## 直接构建程序

使用 Cargo 时，在当前会话指定工具链自带的链接器。

```powershell
$rustBin = Join-Path (rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $rustBin 'x86_64-w64-mingw32-gcc.exe'
cargo build --locked --release --bins
```

`target\release` 中的 `cart.exe` 和 `cart-gui.exe` 应放在一起。想在当前会话试用时，可以为这两个程序指定一个单独的工具目录。

```powershell
$env:CART_INSTALL_ROOT = (New-Item -ItemType Directory -Force .\target\local-tools).FullName
.\target\release\cart.exe list
.\target\release\cart-gui.exe --project .
```

## 开发验证

Rust 测试使用上述链接器设置。PowerShell 和后台集成脚本使用 `target\cart-fixtures\java` 下的 `21.0.1`、`21.0.2` 和 `25.0.2` 三个 OpenJDK 版本目录，每个目录内应有 `bin\java.exe`。按需选择命令执行。

```powershell
cargo test
pwsh -NoProfile -File tests/pwsh.ps1 -Cart target/release/cart.exe -InstallRoot target/cart-fixtures
pwsh -NoProfile -File tests/daemon.ps1 -Cart target/release/cart.exe -InstallRoot target/cart-fixtures
```

运行后台验证时，请使用没有其他 Cart 后台进程的 Windows 登录会话。[`tests/daemon.ps1`](../tests/daemon.ps1) 默认检查连续进入两个新项目、环境恢复，以及后台延迟、无响应和返回错误数据时的行为。追加 `-Measure` 可测量复用已有后台的激活和切换耗时。`-AffinityMask` 可限定本机逻辑处理器。

## 性能测量

首页数据来自 2026 年 12 月 18 日对 Cart 1.0.0 Windows x64 发布版的实测。`cart-1.0.0-windows-x64-setup.exe` 的文件大小为 4,440,975 字节，按 1 MiB = 1,048,576 字节换算为 4.24 MiB。

### 启动内存

每次启动新进程，使用空的工具目录、项目目录和应用数据目录。保留 Windows 自身的文件缓存。按进程 ID 读取 `Win32_PerfRawData_PerfProc_Process`，各项分别取 5 次启动的中位数。

| 进程 | 启动后独占的物理内存 | 含共享部分的物理内存 | 启动至采样时的峰值（含共享部分） |
| --- | ---: | ---: | ---: |
| 桌面应用 `cart-gui.exe` | 8.23 MiB | 30.35 MiB | 32.44 MiB |
| 后台进程 `cart.exe --serve` | 0.78 MiB | 7.04 MiB | 7.04 MiB |

首页采用 `WorkingSetPrivate`，只计算当时由进程独占的物理内存。`WorkingSet` 已包含这部分内存和可共享的代码、系统库等，`WorkingSetPeak` 记录该数值的历史峰值。三列不能相加。

桌面应用在 Windows 11 26H2（26300.10075）物理机上独立启动，主窗口打开并可响应输入后等待 3 秒采样。5 次独占内存为 8.20–8.31 MiB。

后台进程在下述虚拟机中独立启动，返回空工具清单约 3 秒后采样。5 次独占内存为 800–804 KiB。该数值仅计算 Cart 后台进程，PowerShell 和 Java 进程另计。

### PowerShell 自动切换

在 Hyper-V 虚拟机中使用 Windows 11 26H2（26300.9974）、PowerShell 7.7.0 和 OpenJDK 17.0.2、21.0.2。PowerShell 与 Cart 后台在隔离的本地服务会话中运行，都固定在来宾系统的同一个逻辑处理器上（亲和掩码 `0x4`）。虚拟机无法确认它对应宿主机的哪种物理核心。

每轮启动全新的 PowerShell 和 Cart 后台，使用新的应用数据目录和两个新的项目目录。工具目录只放两套 JDK。先在没有 `cart.toml` 的目录激活 Cart，确认项目缓存为空，再连续进入 A 和 B，往返切换四次，离开项目，修改 A 的配置后重新进入。最后在已有 JDK 17 的环境中进入 B 并退出，检查能否恢复原来的版本。

| 操作 | 样本数 | 中位数 | P95 | 最慢一次 |
| --- | ---: | ---: | ---: | ---: |
| 激活 Cart，启动后台并读取两套 JDK 的清单 | 30 | 239.75 ms | 386.82 ms | 467.80 ms |
| 首次进入 A，启用 JDK 17 | 30 | 31.64 ms | 36.72 ms | 46.60 ms |
| 首次从 A 进入 B，切换到 JDK 21 | 30 | 25.62 ms | 37.45 ms | 63.00 ms |
| 在 A、B 间切换，命中会话缓存 | 120 | 1.77 ms | 3.78 ms | 23.72 ms |
| 离开项目，恢复到未设置 Java 环境变量的状态 | 30 | 2.57 ms | 3.60 ms | 7.07 ms |
| 修改 A 的配置后进入，启用 JDK 21 | 30 | 3.45 ms | 6.22 ms | 115.33 ms |
| 离开项目，恢复原有的 JDK 17 | 30 | 1.49 ms | 1.89 ms | 2.36 ms |

激活从读取预生成的 PowerShell 脚本开始，计到后台返回工具清单并完成初始化。目录切换从调用 `Set-Location` 计到同步环境更新结束。两者均不含 PowerShell 进程启动、提示符绘制和校验耗时。P95 取耗时升序排列后第 `⌈0.95 × 样本数⌉` 项。

每次切换后核对当前目录、`JAVA_HOME`、`JDK_HOME` 和 `java.exe` 的实际路径。离开项目时还核对完整的 `Path`，并区分未设置的变量和空字符串。每轮在计时之外分别执行两套 JDK 的 `java -version`。30 次激活和 270 次目录切换全部通过，未出现警告或超时。最慢一次配置更新用时 115.33 ms，正确启用了 JDK 21，已计入统计。100 ms 是后台请求的取消计时，完整的 `cd` 还包含目录处理和环境更新。

### 为什么要连续进入两个新项目

Cart 从当前目录逐级向上查找 `cart.toml`。在本次测试中，起始目录和两个项目目录从盘符根目录算起各有 7 层。每次查找需要 8 次循环条件检查，含最后一次退出检查。激活和首次进入 A 正好累计 16 次。进入 B 时，PowerShell 开始在后台编译这个循环，恰好和第一次读取 B 的配置重叠。可参阅 PowerShell 7.7 的[循环编译阈值](https://github.com/PowerShell/PowerShell/blob/v7.7.0/src/System.Management.Automation/engine/parser/Compiler.cs#L7019-L7021)和[线程池调度代码](https://github.com/PowerShell/PowerShell/blob/v7.7.0/src/System.Management.Automation/engine/interpreter/ControlFlowInstructions.cs#L729-L740)。

在物理机上单独记录管道两端的时间戳，4 轮中后台在请求发出后 1.16–1.53 ms 就写完了回复，但 PowerShell 在 14.34–27.11 ms 后才结束写入等待。将起始目录上移一层后，即时编译和等待峰值一起移到了第三个新项目。为覆盖这类情况，验证时需要同时检查未缓存项目和已缓存项目，并核对切换后实际生效的工具。上述诊断样本单独采集，首页数据使用未添加计时代码的发布版。

## 安装器验收

[`tests/installer.ps1`](../tests/installer.ps1) 会安装、重装和卸载 Cart，并修改测试账户的 PowerShell 配置和注册表。使用一次性的 Windows 标准用户，确保账户尚未安装 Cart，没有 PowerShell profile 或 CMD AutoRun。`-ExpectedUserSid` 填入事先记录的隔离账户 SID，`-Work` 指向尚不存在的目录。按实际版本替换安装包名称。

```powershell
pwsh -NoProfile -File tests/installer.ps1 `
  -Setup target/installer/cart-1.0.0-windows-x64-setup.exe `
  -Work target/installer-smoke -JdkFixtures target/cart-fixtures `
  -ExpectedUserSid '<隔离账户的 SID>' -TempRoot "$env:LOCALAPPDATA\Temp"
```

需要验证从仅含 CLI 的旧版本升级时，追加 `-PreviousSetup '<旧安装包路径>'`。
