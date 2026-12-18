# Solid Background Extractor

**给印花去底，别把小字和细线一起抠掉。**

[![CT 印花对比：原图、Adobe 一键去背景预览、当前 Skill 的透明 PNG 换底效果](assets/ct-comparison.jpg)](assets/ct-comparison.jpg)

同一张 CT 印花，中间的 Adobe 预览只看得见九张切片。右边是 Skill **3 分 05 秒**做出的透明 PNG，标题、小字和分隔线都在，部分切片暗部换到青底上还有透色。开发初期，这张图用 GPT Sol 才把排版和暗部都保住。

适合纯色底的印花、Logo 和图文排版。Agent 分区抠图，换底检查边缘，再交付透明 PNG。

复杂图可以预留 **10 分钟左右**。用 `deepseek-flash`，费用约 **¥1/张**，视修订次数而定。

[下载 ZIP](https://github.com/aovioh/solid-background-extractor/archive/refs/heads/main.zip)，解压到 Codex 技能目录。附上图片，输入 `$solid-background-extractor`。[安装说明](references/runtime.md)
