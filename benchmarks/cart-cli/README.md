# Windows 上的 cart CLI 语言对比

三份 CLI 都支持 `cart env --cwd <绝对路径> --map <绝对路径>`。每次调用读取同一份 UTF-8 映射，从工作目录逐级向上匹配，命中时输出 JDK 根路径的 JSON 字符串，未命中时输出 `null`。另有 `cart noop`，直接输出 `null`，用于估计启动、初始化和输出的固定成本。

## 复现

在 Windows x64 和 pwsh 7.2+ 下，将 Go 1.27.4、Rustup 和 LLVM-MinGW 20261117（UCRT x86_64）的 `bin` 目录加入 `PATH`，然后从本目录执行以下命令。把 JDK 路径换成本机已安装的 JDK 17 和 21。

```powershell
pwsh -NoProfile -File .\build.ps1
pwsh -NoProfile -File .\measure.ps1 -Jdk17 'C:\jdks\jdk-17' -Jdk21 'C:\jdks\jdk-21'
```

Rustup 读取仓库根目录的 `rust-toolchain.toml`，选择 Rust 1.100.0 的 Windows GNU 工具链。上述 LLVM-MinGW 版本包含 Clang 23.1.6（支持 C++23）。Go 禁用 cgo，Rust 使用工具链自带的链接器，C++ 静态链接 C++ 运行库。构建产物在 `out/`。

脚本先验证子目录继承、相对和绝对项目映射、大小写匹配、带空格和中文的工作目录、真实 Java 17/21 命令解析、离开项目后恢复环境，以及错误映射返回非零退出码。三份 CLI 共用同一个 PowerShell hook，解析 JSON 并设置环境。每轮先预热 15 次，再交错采集各实现的 200 个样本。带 hook 的耗时包括 `Set-Location`、启动并等待 CLI、JSON 解析和环境注入，以 p95 总耗时和 M1 的 20 ms 门槛比较。

## 本机结果

2026-11-27，Windows x64 10.0.26300，pwsh 7.6.10。下表是三轮各自 p95 的最小值到最大值。无 hook 的 `cd` p95 为 0.75–0.83 ms。

| 实现 | `noop` p95 | `cart env` p95 | 带 hook 的 `cd` p95 | EXE 大小 |
| --- | ---: | ---: | ---: | ---: |
| Go | 6.65–7.24 ms | 6.83–7.11 ms | 7.60–8.01 ms | 2.65 MiB |
| Rust | 5.38–5.92 ms | 5.50–6.01 ms | 6.62–7.23 ms | 0.85 MiB |
| C++ | 6.86–7.26 ms | 6.89–7.11 ms | 7.72–8.12 ms | 0.79 MiB |

三轮中 Rust 的 hook p95 分别为 7.23、6.76、6.62 ms，Go 为 7.85、8.01、7.60 ms，C++ 为 7.72、7.89、8.12 ms。Rust 比 Go 低约 0.6–1.2 ms。三种实现都达到 M1 的 20 ms 门槛。`noop` 和 `env` 整体耗时接近，说明这份两条记录的映射解析在整个 CLI 调用里占比很小。

若优先考虑目录切换延迟和产物体积，推荐 M1 选 Rust。在不绑核的测试中，Go 也有充足的延迟余量。C++ 的体积略小于 Rust。本实验每次都启动新进程，数据来自预热后的本机重复调用。首次运行、更多映射、实际用户配置和 daemon 的开销需要各自测量。

## E 核复测

使用同一台 i5-13600KF、同一批 EXE 和同一个测试脚本。通过 Windows `GetLogicalProcessorInformationEx` 确认，逻辑处理器 12–19 是 E 核。每组用独立的 pwsh 进程运行三轮，每轮 200 个样本，交替运行全部 8 个 E 核和单个 E 核两组。亲和性设置在 pwsh 进程上，额外用子进程确认继承到的掩码与预期一致。 [Windows 核心拓扑](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-processor_relationship) · [进程亲和性继承](https://learn.microsoft.com/en-us/windows/desktop/api/winbase/nf-winbase-setprocessaffinitymask)

下表为三轮各自 `cd` p95 的范围，单位为毫秒。

| 亲和性 | 无 hook | Go | Rust | C++ |
| --- | ---: | ---: | ---: | ---: |
| 不绑核 | 0.75–0.83 | 7.60–8.01 | 6.62–7.23 | 7.72–8.12 |
| 全部 8 个 E 核 | 1.67–1.78 | 16.20–16.65 | 13.93–14.75 | 16.54–17.24 |
| 单个 E 核 12 | 1.70–1.82 | 24.68–28.46 | 17.84–20.73 | 18.97–22.13 |

单 E 核三轮中，达到 20 ms 门槛的轮数为 Rust 2/3、C++ 1/3、Go 0/3。逐轮比较，Rust 的 p95 比 Go 低 6.8–8.9 ms，p50 低 1.7–2.6 ms。差距主要体现在尾延迟。这组结果来自本机选定的一个 E 核，单核下共享 CPU 时间的影响也包含在测量中。

先在本目录打开一份新的 `pwsh -NoProfile`，然后执行以下命令。掩码对应本机拓扑，其他机器应先查询自己的 E 核编号。

```powershell
# 0xFF000 = E 核 12–19。仅使用 E 核 12 时改成 0x1000。
[Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity = [IntPtr]0xFF000
.\measure.ps1 -Jdk17 'C:\jdks\jdk-17' -Jdk21 'C:\jdks\jdk-21'
```
