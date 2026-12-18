# Solid Background Extractor

**让 Agent 交付生产级抠图。去掉底色，保留细字、细线和主体暗部。**

**CT 印花实测：HY Flash 用 3 分 05 秒保留了标题、小字和分隔线。**

[![同一张 CT 印花：原图、Adobe 一键去背景的界面截图、HY Flash 处理后铺在青色底上的透明 PNG](assets/ct-comparison.jpg)](assets/ct-comparison.jpg)

中图的一键去背景预览里，标题、小字和分隔线不可见。右图保住了整版图文，但部分切片暗部会透出青色。开发初期，这张图需要 GPT Sol 才能同时保住排版和切片暗部。

Agent 按区域保护主体、清理文字边缘，换底复核后再交付透明 PNG。适合纯色底印花、Logo 和复杂图文。

**耗时与成本参考：约 10 分钟/张，DeepSeek Flash 约 ¥1/张。** 随图案复杂度和修订次数浮动。

[下载 ZIP](https://github.com/aovioh/solid-background-extractor/archive/refs/heads/main.zip)，解压到 Codex 的技能目录。附上图片，手动调用 `$solid-background-extractor`。首次配置见[安装说明](references/runtime.md)。
