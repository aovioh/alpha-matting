# Solid Background Extractor

**让 Agent 交付生产级抠图。去掉底色，保留细字、细线和主体暗部。**

[![同一张 CT 印花：原图、Adobe Firefly 一键去背景截图、经 Agent 复核的透明成品](assets/ct-comparison.jpg)](assets/ct-comparison.jpg)

同一张 CT 印花，这次 Firefly 一键去背景的预览留下了九张切片，标题、注释和分隔线几乎全丢了。右图保留了整张印花的版式和切片内的灰阶，青色是用来检查透明边缘的预览底色。

Agent 按区域保护主体、清理文字边缘，换底复核后再交付透明 PNG。适合纯色底印花、Logo 和复杂图文。

**耗时与成本参考：约 10 分钟/张，DeepSeek Flash 约 ¥1/张。** 随图案复杂度和修订次数浮动。

[下载 ZIP](https://github.com/aovioh/solid-background-extractor/archive/refs/heads/main.zip)，解压到 Codex 或 WorkBuddy 的技能目录。附上图片，手动调用 `$solid-background-extractor`。首次配置见[安装说明](references/runtime.md)。
