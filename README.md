# cart

cart 在 Windows 的 PowerShell 7.2+ 会话内，按当前项目的配置切换本机 OpenJDK。

## 使用

将预先解压的 OpenJDK 放在安装根目录的 `java\` 下，每套 JDK 使用 `openjdk-*` 目录名。目录内应有 `release` 和 `bin\java.exe`。将 `cart.exe` 放到 `Path` 后，在需要自动切换的终端运行：

```powershell
$env:CART_INSTALL_ROOT = 'D:\tools\cart'
cart.exe init pwsh | Out-String | Invoke-Expression
cart list
Set-Location D:\projects\my-app
cart use java@21
java -version
```

`cart use java@21` 将本机已安装的最高 21 系列补丁写入当前目录的 `cart.toml`。例如：

```toml
[tools]
java = { distribution = "openjdk", version = "21.0.2" }
```

项目可提交此文件。切目录时，子目录继承最近的 Java 配置；文件路径和修改时间都未变时复用解析结果。在原地修改配置、切 Git 分支或增加本机 JDK 后，可执行 `cart refresh` 立即应用。离开已配置的目录时，cart 恢复激活前的 Java 环境变量并移除自己加入的 `Path` 条目。

## 可选后台加速

在稳定的本机路径保存一次激活脚本：

```powershell
cart.exe init pwsh --daemon | Set-Content -Encoding utf8 'D:\tools\cart\activate.ps1'
```

把以下两行加入 PowerShell 的 `$PROFILE`，路径替换成本机位置：

```powershell
$env:CART_INSTALL_ROOT = 'D:\tools\cart'
. 'D:\tools\cart\activate.ps1'
```

同一 Windows 用户和登录会话共享一个后台。首次激活会按需启动它，后续终端直接连接命名管道。关闭终端或长时间闲置时，后台继续运行。需要停止时，可以在任务管理器中结束后台的 `cart.exe`。升级或移动程序时，先结束旧后台，再重新生成激活脚本。

每次 `cd` 先检查当前会话的配置缓存。缓存未命中时，等后台回复的总预算为 20 ms；激活和 `cart refresh` 的预算为 500 ms。后台超时或不可用时，cart 提示本次注入未完成，恢复原 Java 环境，目录切换仍成功。执行 `cart refresh` 可以重启后台并刷新当前项目。

## 构建和验证

用 mise 安装项目锁定的 Rust，并在本次构建中使用 Windows GNU 工具链自带的链接器。

```powershell
mise.exe trust
mise.exe install
$rustBin = Join-Path (mise.exe exec -- rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $rustBin 'x86_64-w64-mingw32-gcc.exe'
mise.exe exec -- cargo test
mise.exe exec -- cargo build --release
pwsh -NoProfile -File tests/pwsh.ps1 -Cart target/release/cart.exe -InstallRoot target/cart-fixtures
pwsh -NoProfile -File tests/daemon.ps1 -Cart target/release/cart.exe -InstallRoot target/cart-fixtures
```

端到端测试使用复制到 `target/cart-fixtures/java` 的 OpenJDK 21.0.1、21.0.2 和 25.0.2。运行后台测试前，请使用没有其他 cart 后台运行的 Windows 登录会话。后台测试支持 `-Measure` 来记录激活、目录切换和内存数据。若要限制测试使用某个 E 核，可传入本机对应的 `-AffinityMask`。
