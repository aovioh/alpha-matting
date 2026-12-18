# Solid Background Extractor

**像做化学实验一样，从一张合并了图层的印花稿里，提纯出一层干干净净的透明图案。**

[![CT 印花去底对比，左为黑底原稿，中为 Adobe Firefly 一键去背景预览，右为当前 Skill 导出的透明 PNG 叠在青绿色衬底上](assets/ct-comparison.jpg)](assets/ct-comparison.jpg)

右图特意垫了一层青绿色。原稿里的黑底退得干不干净，看血管纹路之间的空隙就知道了。中间预览里看不到的编号、分隔线和页脚那五行英文，右图也都保留了下来。

## 白字边上那一圈灰

把黑底白字放大看，笔画边缘有一圈深浅不一的灰。删掉它，字就瘦了。留下它，换个浅底又会露出黑边。

这圈灰里，白字和黑底已经混在了一起。Agent 会根据两者的颜色，算出每个像素里白色占多少，再把它还原成相应透明度的白。**笔画保留了原来的粗细，黑底却没跟过来。**

同一张稿里的文字、线条和图像，Agent 会分开处理，换几种底色检查、修边，最后合成一张透明 PNG。

## 试一张

上面这张印花用了 **3 分 05 秒**。复杂图建议预留 **10 分钟**。用 `deepseek-flash` 处理，费用约 **1 元一张**，视修订次数而定。

[下载 ZIP](https://github.com/aovioh/solid-background-extractor/archive/refs/heads/main.zip) · [安装说明](references/runtime.md)

装好后，把一张纯色底的印花稿和下面这句话一起发给 Agent。

> $solid-background-extractor 帮我去掉底色，保留整版印花。
