# Cart 原生界面评审版

从仓库根目录打开 `target/x86_64-pc-windows-gnu/release/cart-gui.exe`。在「本机工具」点 Java，切到「官方版本」，点击 25.0.1 **所在行的「安装」**。可以展开安装包和校验值，也可以按 Esc 取消，焦点会回到刚才的安装按钮。点击「确认安装」可体验进度反馈，随后在「已安装」中查看结果。重开窗口会恢复初始示例数据。

| 本机工具 | 版本详情 |
| --- | --- |
| ![四种工具及全局版本](home.png) | ![Java 已安装版本](detail.png) |
| **选择官方版本** | **安装确认** |
| ![筛选和选择 Java 版本](versions.png) | ![含来源、平台和目标路径的安装确认](confirmation.png) |

首页的「安装版本」也可以直接进入所选工具的官方版本页。[选择工具](picker.png) · [展开安装包详情](package.png)

[查看发布版主流程动图](main-flow.gif)

## 可体验的交互

- 鼠标悬停时，卡片上浮、插图轻转、箭头变色。点击工具或返回时，首页和详情横向过渡。版本标签有下划线动画，安装弹窗在模糊背景上淡入。界面遵循 Windows 的客户端动画开关。
- Tab 在可用操作间移动。首页方向键选择工具，版本行用上下键选择，Home 和 End 可到首尾版本。Enter 激活操作，Esc 退出弹窗或返回工具页。搜索支持前缀、精确匹配和清除筛选。
- 已安装版本提供详情、示例诊断和全局版本切换。导入 ZIP 可以选择本地文件，并填写版本、可选摘要和覆盖选项。确认操作只更新会话中的示例清单。
- 项目页可以切换目录、查看版本来源、保存或移除目录覆盖，并一次补齐缺失版本。设置页提供两个滑动开关、示例规则编辑和启动器刷新。各页共用底部操作日志。[项目页](project.png) · [设置页](settings.png)

## 布局与评审边界

- 标准截图取自 Windows x64、100% 缩放、900 × 590 像素窗口。660 × 490 窗口使用顶部导航，并压缩卡片与版本行间距。[紧凑首页](home-compact.png) · [紧凑详情](detail-compact.png)
- 两台可用显示器均为 96 DPI。144 DPI 图使用同一发布版的布局处理程序，在 990 × 735 像素窗口中采集。真实 Windows 150% 系统缩放、跨屏切换以及系统文件选择器仍待实机复核。[144 DPI 首页](home-144dpi.png) · [144 DPI 官方版本](versions-144dpi.png)
- 字形和模糊效果由 Windows GDI+ 绘制，字体渲染和阴影与浏览器参考图存在细微差异。项目清单、安装、诊断、规则编辑和终端开关均使用会话内示例数据。后台接口属于下一阶段。

## 重新构建

在仓库根目录用 PowerShell 运行以下命令，使用项目固定的 Rust 工具链。

```powershell
$target = 'x86_64-pc-windows-gnu'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "$(rustc --print sysroot)/lib/rustlib/$target/bin/self-contained/x86_64-w64-mingw32-gcc.exe"
cargo build --locked --release --target $target --bin cart-gui
```
