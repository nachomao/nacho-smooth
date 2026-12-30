# 参与修改 Nacho Smooth

[English](CONTRIBUTING.md) | 简体中文

> **署名声明：** Nacho Smooth 是 **fursonek** 原作 **Smooth**（v0.7.1，[https://github.com/fursonek/smooth](https://github.com/fursonek/smooth)）的分支，采用 GPL-3.0-only 许可证（见 [LICENSE](LICENSE)），由 Nacho 维护。

动手之前建议先读一遍 [docs/DESIGN.md](docs/DESIGN.md)（英文全文，文首附中文导读），篇幅不长，写明了代码必须守住的几条基本原则。

## 编译与运行

只需要安装 [Rust](https://rustup.rs) 和 Visual Studio C++ 生成工具即可。

```
cargo build -p nacho-smooth-shell --profile fast     几秒就能编好，运行表现接近 release
target\fast\nacho-smooth.exe --try                   在系统任务栏旁运行，不接管任何快捷键
```

开发调试请尽量用 `--try`。如果确实隐藏了系统任务栏又出了意外，执行 `nacho-smooth --restore` 就能立刻恢复。

## 提交改动前

```
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

- 逻辑尽量放在 `core` 里并写好单元测试。只要能测的 bug 修复，都应附带一个修复前会失败的测试。
- 改了界面视图请顺手出图检查：`nacho-smooth --render home out.png`，分别看深色、浅色主题，再跑一次 `de` 或 `ru`（文案偏长）。这条命令还会把放不下的文字直接报出来。
- 静置时不准空转。改动计时器或动画后，务必观察空闲状态下的 CPU 占用。
- 凡是动到任务栏的代码，都要经得起任意时刻被 `taskkill /F` 强杀。
- `unsafe` 只留在 `platform`、`compose` 和 `shell` 里少数几个窗口文件中，并紧贴着真正需要它的那次调用。
- 所有界面文案都走 `tr("…")`。英文原文作 key，其他语言在 `crates/core/src/lang/` 下按行维护。带变量的句子写成一条含 `{}` 的完整文案，不要把几段文本拼在一起——不同语言的语序不一样。
- 引入新依赖要有充分理由。项目的依赖刻意保持精简。

## 语言支持

顺手修一行翻译就很好，非常欢迎。如果要新增一门语言，复制一份 `lang/pl.txt`，再把语言名加到 `i18n.rs` 的 `languages!` 宏里即可。设置列表、Windows 语言自动识别和 `--render` 都会自动接上，测试也会检查翻译条目是否齐全。文件顶部的元信息指令如下：

- `@tags`：Windows 对应的区域标签（例如 `zh-TW|zh-HK`）。只有跟文件名不一致时才需要写。
- `@plural`：复数规则，可选 `one`、`one-other`、`french`、`latvian`、`czech`、`polish`、`east-slavic`、`lithuanian`、`romanian`、`slovenian` 或 `arabic`。具体含义见 `i18n.rs` 里的 `Rule`。键名带 `one|many` 的条目需要按对应规则填够形式；数字会放在前面，或者填进 `{}` 的位置。阿拉伯语有六种形式，不含 `{}` 的形式单独成词（比如“两个窗口”就是一个词）。
- `@direction`：从右到左书写的语言填 `rtl`，整个界面布局会自动镜像翻转。
- `@digits`：如果不使用 `0` 到 `9`，写该文字体系的零位数字（例如 `۰`）。译文里照常写 `0` 到 `9`，显示时会自动转换，也会配合 Windows 区域设置处理。
- `@half_days`：12 小时制的上下午格式，例如 `上午{}|下午{}`；不写则默认 `{} AM` 和 `{} PM`。
- `@long_date`、`@month_year`、`@months`（日期中的月份）、`@months_nominative`（独立显示的月份）、`@days`、`@days_short`、`@units`。
- `@percent`、`@pair` 和 `@first_day`：仅在惯例不同时填写，例如土耳其语的 `%{}`、法语冒号前带不换行空格的 `{} : {}`，以及表示每月第一天的 `1er`。
- `@add_…`：添加日程或启动计时器时识别的自然语言词汇，用逗号分隔：
  - `@add_short`：同时也是常见普通词的星期缩写；
  - `@add_joiners`：放在日期或时间前的连接词（如 `"on"`、`"at"`）；
  - `@add_at`：只放在时间前的连接词；
  - `@add_plain`：能把日期旁或句尾的纯数字变成小时数的词（如 `"tomorrow at 5"`）；
  - `@add_midday`（中午 12:00）与 `@add_tonight`（今晚，如 `"heute Abend"`）；
  - `@add_half`：跟在整点后面表示加半小时的词（如 `"y media"`）；
  - `@add_more`：跟在时间后面、表示还有暂不支持的后续表述的词（如 `"a las 9 menos cuarto"`）；
  - `@add_endings`：跟在数字后面的后缀（如 `"15 te"`）；
  - `@add_months`：除前面已定义之外的月份简称；
  - `@add_ordinals`：日期数字后的序数后缀（如 `"5th"`）；
  - `@add_of`：日期与月份之间的连接词（如 `"5 de enero"`）；
  - `@add_date_joiners`：仅用于具体日期、不用于普通星期或时间的连接词（如 `"no dia 5 de março"`）；
  - `@add_year`：年份后的后缀；
  - `@add_articles`：冠词，跟在它们后面的星期简称会被当成普通词（如 `"the sun"`、`"la mer"`）。
  用不到的项直接省略即可。

改完后可以用 `nacho-smooth --render settings-general out.png de` 检查效果，并顺便看看较窄的界面：`quick`、`home`、`settings-bar` 和 `settings-ai`。有文字被截断时命令会直接列出来。

## 发布新版本

1. 在 [CHANGELOG.md](CHANGELOG.md) 顶部新增 `## x.y.z` 一节。这里的内容会直接用作发布说明，也是用户更新前看到的文本——请只用标题、列表和普通句子，应用内不渲染其他格式。
2. 同步修改 `Cargo.toml` 里的版本号，运行 `cargo check` 让 `Cargo.lock` 跟着更新。
3. 提交更改，打标签 `git tag vx.y.z`，然后推送：`git push origin main vx.y.z`。

[发布工作流](.github/workflows/release.yml)会核对这三处版本号是否一致，跑测试、编译产物，并发布到 GitHub Releases（`https://github.com/nachomao/nacho-smooth/releases`），应用内会自动检查这里的新版本。

## 反馈问题

请写明你的 Windows 版本号（运行 `winver` 查看）、显示器数量与缩放比例，以及加上 `--try` 是否同样复现。如果程序异常退出，请附上 `%LOCALAPPDATA%\Nacho Smooth\crash.txt`。

## 许可证

对 `motion`、`shapes` 和 `compose` 的贡献采用 MIT 或 Apache-2.0 许可证（由使用者任选）；其余部分采用 GPL-3.0 许可证。
