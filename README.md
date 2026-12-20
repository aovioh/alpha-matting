# Alpha Matting

对图案剔除背景（越纯做得越干净），得到生产级透明PNG素材。这个 Agent Skill 会分区处理文字、线稿和图像，清除抗锯齿边缘混入的底色，再换底检查结果。

[![黑底原图、Adobe Firefly 一键去背景预览、当前 Skill 导出的透明 PNG 在青绿色衬底上的效果](assets/ct-detail.jpg)](assets/ct-comparison.jpg)

*不少自动抠图工具能在 10 秒内去掉背景，一些端侧模型也能做到。难的是把多个主体都留下来。图 2 的 Adobe Firefly 预览里，九张切片都在，小字和分隔线都**丢失了**！本 Skill 先将图像分层，再把切片、文字和线条分别从背景中提取出来。*

右图耗时 **3 分 05 秒**。青绿色衬底透过了血管之间的空隙。放大原图对照，切片编号、分隔线和页脚的五行小字都在。

## 快速开始

适用于 Windows x64。以 Codex 为例，需使用能查看图片的 Agent。

[下载 Windows x64 安装包](https://github.com/aovioh/alpha-matting/releases/latest/download/alpha-matting-windows-x64.zip)，将解压后的 alpha-matting 文件夹放到下方路径，确保 `SKILL.md` 就在该目录内。

```text
%USERPROFILE%\.codex\skills\alpha-matting\
```

新开对话，附上 JPG 或 PNG，手动调用 Skill。

```text
$alpha-matting 去掉背景，保留文字和图案。
```

输出与原图同目录，如 `artwork.jpg` → `artworktransparent.png`。自动裁掉四周的透明留白，保留原文件。

- **环境**　内置 Rust 程序、MobileSAM ONNX 模型和运行库。解压后可离线运行，无需安装 Python、Git 或 PyTorch。
- **开销**　复杂图可预留 10 分钟。用 `deepseek-flash` 约 ¥1/张，取决于修订次数。

<details>
<summary>它到底做了什么？比作者自己用PS抠的还干净！</summary>

白字边缘的抗锯齿像素已经混入了黑色。直接删除纯黑像素，这些灰色就会留在笔画周围。

| 边缘像素 | 叠在黑底上 | 叠在白底上 |
| --- | --- | --- |
| 原稿中的灰色 `#808080` | 灰色 | 灰色 |
| 恢复透明度后的白色 `#FFFFFF80` | 灰色 | 白色 |

在这个例子里，脚本根据已知的黑底和白字反推像素的透明度。这样既保留了笔画边缘的平滑过渡，换底后也不会留下一圈灰。

</details>
