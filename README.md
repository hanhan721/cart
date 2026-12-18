# Cart

**Windows x64 上的开发工具版本管理器。** 用桌面应用或命令行安装和切换 Java、Node.js、Go、Python，也能把本机的 Maven 等工具纳入项目配置。

一个项目用 JDK 17，另一个用 JDK 21？给每个项目选一次版本。启用 PowerShell 自动切换后，进入项目目录时，`java` 和 `JAVA_HOME` 一起切换，离开时恢复原来的环境。

[快速开始](#快速开始) · [使用手册](docs/guide.md) · [CLI 命令](docs/guide.md#命令行参考) · [GUI 操作](docs/guide.md#桌面操作) · [资源占用与性能](#资源占用与性能) · [Apache 2.0](LICENSE)

![Cart 本机工具页，四张卡片分别显示 Java、Node.js、Go 和 Python 的已安装版本数及全局默认值](docs/screenshots/tools.png)

## 快速开始

在本仓库的 **Releases** 中下载 `cart-<版本>-windows-x64-setup.exe`，或[从源码构建安装包](docs/development.md#构建安装包)。按[安装向导](docs/guide.md#安装与升级)选择工具目录，完成后重新打开终端或 IDE。自动切换需要 PowerShell 7.2+。

例如，要让当前项目使用 Java 21，可以任选一种方式。

- **桌面应用**　从开始菜单打开 Cart，点 **工具 → 安装版本 → Java**。在「版本库」点 **刷新版本库**，搜索 `21` 并安装。然后到 **项目 → 选择目录**，在 Java 下拉框选中刚安装的版本。
- **命令行**　在项目根目录执行以下三条命令，安装 Java 21、固定项目版本，并查看项目实际运行的 Java。

```powershell
cart install java@21
cart use java@21
cart exec -- java -version
```

两种方式都会把选中的**精确版本**写入当前目录的 `cart.toml`。将它提交到仓库后，团队成员在该文件所在目录运行 `cart install` 即可补齐缺少的内置工具。

## 按项目管理工具版本

Cart 为每个工具单独查找版本。下图中的 `shop\api` 指定了 Java、Go 和 Maven，从 `shop` 继承 Node.js，Python 则沿用 Windows 用户的默认版本。点 **一键安装** 可以补齐当前目录缺少的 Java 和 Go。[查看这两个目录的配置](docs/guide.md#版本从哪里来)

![Cart 项目页按工具显示当前目录、上级目录和全局默认三个版本来源，并提示安装缺少的 Java 和 Go](docs/screenshots/project-install.png)

| 常见需求 | Cart 的做法 |
| --- | --- |
| 只给一个子项目换 JDK | 在子目录运行 `cart use java@21`。其他工具继续继承，`cart unuse java` 可恢复继承。 |
| 在多个终端间反复切换项目 | PowerShell 先查当前会话的配置缓存。启用[后台加速](docs/guide.md#cart-init-pwsh)后，同一 Windows 登录会话的终端和桌面应用可共享工具清单与项目缓存。 |
| 让新开的终端和 IDE 使用同一套默认工具 | `cart use -g java@21` 更新当前用户的 `Path`、`JAVA_HOME` 和 `JDK_HOME`。桌面端可[预览变更和撤销](docs/guide.md#设置和撤销全局默认版本)。 |
| 用另一版工具临时跑一次 | `cart exec java@25 -- java -version` 用已安装的 Java 25 运行一次，项目配置保持原样。 |
| 在内网或离线机器上安装 | 可[导入本地 ZIP](docs/guide.md#cart-import)，或给 Maven 等[自定义工具](docs/guide.md#添加自定义工具)导入解压目录。在线下载支持续传和 SHA-256 校验。 |
| 排查「选了一个版本，跑的却是另一个」 | `cart list --details` 查看选择来源和路径，`cart doctor` 核对项目工具实际报告的版本。 |

## 资源占用与性能

Windows x64 安装包 `cart-1.0.0-windows-x64-setup.exe` 为 **4.24 MiB**，包含桌面应用、命令行和工具启动器。JDK 等开发工具按需下载或导入。

桌面应用启动后独占约 **8.22 MiB** 物理内存。每次使用全新进程和空数据目录，在主窗口打开 3 秒后记录，取 5 次的中位数。详见[测量方法](docs/development.md#性能测量)。

## 帮助与贡献

完整参数、操作步骤和故障排查见 [Cart 使用手册](docs/guide.md)。遇到问题可在本仓库提交 Issue，附上 Windows 和 PowerShell 版本、复现步骤、预期结果与实际输出。参与开发请参阅[构建与验证](docs/development.md)。

## 许可证

Cart 采用 [Apache License 2.0](LICENSE) 开源。
