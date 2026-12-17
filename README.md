# Solid Background Extractor

用于 Codex 和 WorkBuddy 的去背景 Skill。适合纯色或近纯色底上的文字、Logo、插画和印花图案，能清理抗锯齿边缘残留的底色。对于照片、光晕和毛发等混合内容，按区域处理，并在交付前查看不同底色上的实际效果。

## 安装（Windows）

1. 在 GitHub 点 **Code → Download ZIP**，解压后将包含 `SKILL.md` 的文件夹命名为 `solid-background-extractor`。请保留整个文件夹，其中包括脚本和随附的 MobileSAM。
2. 将文件夹放入所用应用的技能目录。Codex 默认使用 `%USERPROFILE%\.codex\skills\`，WorkBuddy 使用 `%USERPROFILE%\.workbuddy\skills\`。安装后在新对话中使用。
3. 如果没有可用的 Python 环境和依赖，可以在技能目录中打开 PowerShell，运行一次以下命令。安装会先检查已有环境，按需从清华镜像获取 Python 和依赖。后续处理复用该环境，正常运行可离线完成。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\launch.ps1 init
```

## 使用

把图片交给 Agent，然后说：

> 帮我把这张图的纯色背景去掉，保留主体内部的暗部，检查文字边缘有没有残留底色。

也可以一次给多张图。简单图可以合批查看，复杂图独立处理；同一批需要 MobileSAM 的任务可以共用一次模型加载。内部疑似镂空可以按编号选取，修补后会重新检查边缘。所有成品都经过视觉审核。

成品保存到原图旁边，命名为 `原文件名transparent.png`（例如 `logo.jpg` → `logotransparent.png`）。四周完全透明的空白会被裁掉，原图和已有成品会保留。

复杂纹理背景通常需要其他方案。扁平图中的主体暗部可能与底色相同，光晕和细毛的透明度也需要根据现有像素估计，适合在浅底和深底上都检查一下。

操作入口见 [SKILL.md](SKILL.md)，批处理和局部修订见 [生产指南](references/production.md)，首次安装与迁移见 [环境说明](references/runtime.md)。

随附的 MobileSAM 源码和权重的出处及许可见 [第三方声明](THIRD_PARTY_NOTICES.txt)。
