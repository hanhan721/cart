# cart list 激活与全局缓存待办

`cart list` 目前只回答「装了什么」,回答不了三个更常见的问题:当前位置激活了 Cart 的哪些环境、当前 Windows 用户的全局选择是什么、哪些版本装了却没人引用。本文记录把 `cart list` 升级为「激活状态视图」+「全局缓存视图」的待办。

## 1. 现状

- `cart list`(`src/main.rs` 的 `list`)只做一件事:遍历 `CART_INSTALL_ROOT` 下所有有规则的工具版本,逐行输出 `tool@version\t目录路径`。不区分工具是否在当前位置激活、是否为全局选择、是否无人使用。
- 全局选择状态其实一直有:用户级工具选择写在 `HKCU\Software\cart-cli\GlobalTools`(bin 目录值),配套的 `JAVA_HOME` / `JDK_HOME` 等写进 `HKCU\Environment`(见 `src/user_env.rs` 的 `set` / `apply`)。但这些数据只有写入路径,`cart list` 不读取,用户只能打开注册表编辑器查看。
- 项目激活状态可由 `project_selection`(`src/main.rs`)向上查找 `cart.toml` 推导出来,但 `list` 不展示;也没有任何命令提供「当前位置会激活哪些工具版本、设置哪些环境变量」的一览。
- `cart use -g` 支持 `-g` 放版本前后,但 `cart list` 尚无 `-g`,也没有「未使用版本」的概念。

## 2. 目标

让 `cart list` 输出每行安装的版本时,同时标记它当前的三种身份;新增 `cart list -g` 展示全局缓存的激活情况,并**把本地已存在、但全局没有任何地方引用的版本也显示出来**(即未使用/孤立版本)。

| 命令 | 展示内容 |
|---|---|
| `cart list` | 全部已安装版本;标记并置顶「当前位置激活的工具及版本」,并显示该工具激活时注入的环境变量(如 `JAVA_HOME` / `JDK_HOME`)。 |
| `cart list -g` | 全局缓存(注册表 `GlobalTools` + `Environment`)内的激活情况;同时列出本地已安装、但全局未引用的版本。 |
| `cart list <工具>` | 单工具过滤,沿用现有语义,叠加上述标记。 |

**范围约束(非缓存内的不管)**:`-g` 只报告「全局选择缓存(`GlobalTools`)＋ 已安装清单」这两类数据,不枚举用户环境变量里与 Cart 无关的其他项。

## 3. 待办

### 3.1 输出格式与兼容性

- 现有输出是 `tool@version\t路径`,`tests/java_shim.rs` 与 `tests/installer.ps1` 断言 `cart list` 输出包含 `llvm`、`cart list node` 等文本。升级时**保留逐行 `tool@version\t路径` 的结构**,状态用追加列或行内标记表达,避免破坏既有断言(或同步更新测试并说明理由)。
- 状态标记待定,例如 `(active)` / `(global)` / `(unused)`,或增加一列;中英文文案走 `messages::choose` 的既有模式,与安装语言一致。
- 位置激活的工具应**置顶或显著标识**,未使用的版本保持原样列出但不喧宾夺主。

### 3.2 当前位置激活状态

- 复用 `project_selection(&env::current_dir()?, None)` 拿到当前目录向上继承的项目选择,再用 `tools::select` 解析出实际版本;对每个激活工具显示其 `home_env`(如 `JAVA_HOME`、`JDK_HOME`)与加入 `Path` 的 bin 目录,即「当前位置激活了 Cart 的哪些环境」。
- 无 `cart.toml` 配置的目录:全部版本按未使用列出,不报错(与现行为一致)。
- 这一视图本质是 `Update-CartEnvironment(init.ps1)` 的只读预览(干跑),不修改任何环境或配置。

### 3.3 全局缓存激活情况(`cart list -g`)

- 在 `src/user_env.rs` 增加只读访问:枚举 `HKCU\Software\cart-cli\GlobalTools` 的取值名与 bin 路径(复用现有 `Key` / `RegGetValueW` 基础设施),并读取 `HKCU\Environment` 中对应的 `home_env` 变量当前值。
- 把 `GlobalTools` 里的 bin 路径映射回安装清单:找到 `exe` 的父目录等于该 bin 的安装版本,标为 `(global)`;记录指向已不存在安装的「悬空」选择并提示(对应 `user_env.rs` 注释「老目录在安装被移除后仍会记住」的场景)。
- **未使用版本**:本地已安装、但既不在全局缓存引用、也不在任何当前位置激活的版本,逐行显示并标 `(unused)`,满足「全局没有地方使用的也显示出来」。
- 一致性提示:全局 `home_env` 环境变量的当前值若与全局选择指向的版本不相符(例如被其他程序覆盖),列出差异。

### 3.4 数据来源与后台的关系

- `list` 直接 `discover` 安装清单(现状),不依赖 daemon;`-g` 的注册表读取也同步完成,保持命令可随时在激活或未激活的终端运行。
- 如需与 daemon 的 `--inventory` 缓存对齐(容量、失效),明确 `cart refresh` 后 `list` 的刷新语义,避免与 `daemon.rs` 的 `inventory` op 产生两套清单。

### 3.5 文案与文档

- 新增状态标记、悬空选择、环境变量不一致提示的中英文文案(加入 `src/messages.rs` 或对应模块的 `choose` 调用)。
- README「使用」一节补充 `cart list` 与 `cart list -g` 的示例输出与状态含义。

## 4. 验收锚点

- 配置了 `java@21.0.2` 的项目目录内运行 `cart list`,能一眼看出 21.0.2 是当前位置激活的版本,并显示 `JAVA_HOME` / `JDK_HOME` 指向其 home。
- 运行 `cart use -g java@21` 后运行 `cart list -g`,能看到全局选择为 21 系列、对应版本标 `(global)`,其余已安装版本标 `(unused)`。
- 全局选择的版本被删掉后,`cart list -g` 能指出该选择悬空,而不是静默忽略。
- 无配置目录、中文/英文环境、daemon 关闭三种情况下输出稳定且不报错;既有 `cart list <工具>` 过滤与相关测试不回归。