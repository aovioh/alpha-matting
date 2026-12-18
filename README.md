# Solid Background Extractor

从纯色背景中提取图案，导出透明 PNG。这个 Agent Skill 会分区处理文字、线稿和图像，清除抗锯齿边缘混入的底色，再换底检查结果。

[![黑底原图、Adobe Firefly 一键去背景预览、当前 Skill 导出的透明 PNG 在青绿色衬底上的效果](assets/ct-comparison.jpg)](assets/ct-comparison.jpg)

右图耗时 **3 分 05 秒**。青绿色衬底透过了血管之间的空隙。放大原图对照，切片编号、分隔线和页脚的五行小字都在。

## 快速开始

适用于 Windows x64。以 Codex 为例，需使用能查看图片的 Agent。

[下载 ZIP](https://github.com/aovioh/solid-background-extractor/archive/refs/heads/main.zip)，解压到下方路径，确保 `SKILL.md` 就在该目录内。

```text
%USERPROFILE%\.codex\skills\solid-background-extractor\
```

新开对话，附上 JPG 或 PNG，手动调用 Skill。

```text
$solid-background-extractor 去掉背景，保留文字和图案。
```

输出与原图同目录，如 `artwork.jpg` → `artworktransparent.png`。自动裁掉四周的透明留白，保留原文件。

- **环境**　已内置 MobileSAM 源码和权重。首次运行按需安装 Python 和依赖，后续复用。[环境配置](references/runtime.md)
- **开销**　复杂图可预留 10 分钟。用 `deepseek-flash` 约 ¥1/张，取决于修订次数。

<details>
<summary>它到底做了什么？比作者自己用PS抠的还干净</summary>

用 PS 抠图时，最费工夫的是修边。选区往里收一点，细线容易断。往外放一点，又会把底色带进来。

Agent 先把文字、线稿和图像分开处理，遇到复杂轮廓时会用 MobileSAM 辅助划分区域。脚本再根据前景和背景的颜色，逐像素估算边缘原本的颜色和透明度。

最后，Agent 会换几种底色放大检查。哪一处还有杂边、哪一笔被抠断了，就单独修那一处。

</details>
