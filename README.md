# Solid Background Extractor

一款专为印花抠图做的 Agent 技能。给它一张纯色底的设计稿，拿回一张透明 PNG。

[![CT 印花对比，左为原图，中为 Adobe Firefly 一键去背景预览，右为当前 Skill 的透明 PNG 换上青底后的效果](assets/ct-comparison.jpg)](assets/ct-comparison.jpg)

**看最下面那五行英文。** 中间的预览里，九张 CT 都在，下面的小字却没了。手里要是没有分层稿，光把这几行字排回原样，就得花不少工夫。

右图用了 **3 分 05 秒**。从每幅切片旁的编号到页脚的整段英文，都沿用了原稿。不过，部分切片的暗部仍有透色。

白字印在浅色衣服上，边缘哪怕只留一圈黑也很显眼。Agent 会把文字和图案分开抠，换上深浅几种底色，放大检查，再把有问题的地方单独修一遍。

## 试一张

复杂图建议预留 **10 分钟**。用 `deepseek-flash` 约 **1 元一张**，费用随修图次数浮动。

[下载 ZIP](https://github.com/aovioh/solid-background-extractor/archive/refs/heads/main.zip) · [安装说明](references/runtime.md)

装好后，把原图和下面这句话一起发给 Agent。

> $solid-background-extractor 帮我去掉底色，保留整版印花。
