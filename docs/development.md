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

运行后台验证时，请使用没有其他 Cart 后台进程的 Windows 登录会话。给 [`tests/daemon.ps1`](../tests/daemon.ps1) 追加 `-Measure` 可记录 Cart 的激活耗时、目录切换耗时和内存占用。`-AffinityMask` 可限定本机逻辑处理器。

## 性能测量

首页数据来自 2026 年 12 月 18 日对 Cart 1.0.0 Windows x64 发布版的实测。`cart-1.0.0-windows-x64-setup.exe` 的文件大小为 4,441,019 字节，按 1 MiB = 1,048,576 字节换算为 4.24 MiB。

### 启动内存

每次启动新进程，使用空的工具目录、项目目录和应用数据目录。保留 Windows 自身的文件缓存。按进程 ID 读取 `Win32_PerfRawData_PerfProc_Process`，各项分别取 5 次启动的中位数。

| 进程 | 启动后独占的物理内存 | 含共享部分的物理内存 | 启动至采样时的峰值（含共享部分） |
| --- | ---: | ---: | ---: |
| 桌面应用 `cart-gui.exe` | 8.22 MiB | 30.34 MiB | 32.42 MiB |

首页采用 `WorkingSetPrivate`，只计算当时由进程独占的物理内存。`WorkingSet` 已包含这部分内存和可共享的代码、系统库等，`WorkingSetPeak` 记录该数值的历史峰值。三列不能相加。

桌面应用在 Windows 11 26H2（26300.10075）物理机上独立启动，主窗口打开并可响应输入后等待 3 秒采样。5 次独占内存为 8.19–8.23 MiB。

## 安装器验收

[`tests/installer.ps1`](../tests/installer.ps1) 会安装、重装和卸载 Cart，并修改测试账户的 PowerShell 配置和注册表。使用一次性的 Windows 标准用户，确保账户尚未安装 Cart，没有 PowerShell profile 或 CMD AutoRun。`-ExpectedUserSid` 填入事先记录的隔离账户 SID，`-Work` 指向尚不存在的目录。按实际版本替换安装包名称。

```powershell
pwsh -NoProfile -File tests/installer.ps1 `
  -Setup target/installer/cart-1.0.0-windows-x64-setup.exe `
  -Work target/installer-smoke -JdkFixtures target/cart-fixtures `
  -ExpectedUserSid '<隔离账户的 SID>' -TempRoot "$env:LOCALAPPDATA\Temp"
```

需要验证从仅含 CLI 的旧版本升级时，追加 `-PreviousSetup '<旧安装包路径>'`。
