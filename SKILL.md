---
name: alpha-matting
display_name: 抠图
display_name_en: alpha-matting
disable-model-invocation: true
description: Windows x64 原生抠图。对纯色或近纯色底的文字、Logo、线稿、照片混排和软边图案做分区去底，视觉审核后输出紧裁透明 PNG。
---

# Alpha Matting

在源图目录工作。下文 EXE 代表本技能的 `bin/alpha-matting.exe`。本地计算离线运行，不安装环境。不把历史透明成品当输入或答案。输入为原始 JPG/PNG，优先使用 sRGB。区分去除外围背景、去除所有同色像素和修复旧透明图。主体内部同色暗部、文字内孔和低透明度光效要按设计意图分别判断。

## 单图

1. `EXE start IMAGE`，使用返回的 run（下称 RUN），打开 source 原图。brief 里的底色、颜料和框只作建议。必要时看 coordinate_view；图内坐标均按方向校正后的原尺寸计算。已有透明度或边框不可靠时明确测量底色，不能取全透明位置的隐藏颜色。
2. 确认平面文字或线稿后可直接 `EXE flat RUN "保留目标和选法依据" --source-viewed`。其他情况按[配方说明](references/production.md)写 RUN/recipe.json，再执行 `EXE process RUN recipe.json --source-viewed`。只填确实观察到的事实。
3. 在返回的 evidence 目录查看 review.png（上排白、黑、青底，下排 Alpha、原图、选区）和 edge.png。检查每处小字、细线、孔洞、浅色点、暗部和所有独立主体的交界。看不清用 `EXE detail RUN X Y W H`；`EXE details RUN ID` 返回单层和边缘证据。查看实际文件，不能只看数字。
4. 将当前轮审核写入 RUN/review.json，再 `EXE decide RUN review.json`。仅当确实通过且 status 为 approved，协调者才执行 `EXE finish RUN`。审核记录格式如下，替换版本号和观察。
```json
{"revision":1,"decision":"pass","notes":"填写实际检查的部位、保留效果和局限","viewed":["light","dark","color","alpha","region_overlay","edge_detail"]}
```

## 选法和修订

| 画面依据 | profile |
|---|---|
| 有限颜料、字形、网点 | flat，颜色反算，无 SAM |
| 连续色调和实心内部 | subject，内部保护、窄边反算 |
| 文字与其他成分交错 | mixed，单独圈定文字和主体 |
| 实心表面与渐隐光效 | glow，表面与光效分开求解 |
| 重复独立的切片 | ct，每个目标各自定位，检查内部灰阶 |
| 毛发或细碎软边 | fur，透明底和专用求解器 |

区域交错、方法假设不明或审核发现异常时先读[诊断方法](references/diagnosis.md)。区分观察和猜测，同位置对照原图、选区、单层与最终图。框只限定范围，执行顺序不能证明像素归属。SAM 只提供轮廓参考。不要用硬保护掩盖软边缺陷。

出现异常按[局部修订](references/production.md#局部修订)记录 revise 和失败区域，验证原因后只改相关因素。最多修两次。对照改善与损失，未解决用 blocked，不重开任务逃避上限。数值通过不能代替视觉审核。

## 批量与交付

多图先 `EXE batch-sheet IMAGE1 IMAGE2 ...`，看全部编号原图。确认简单的图用 batch-flat 集中处理、逐项审核。复杂或不确定的图，协调者先查宿主实际剩余空位，执行 `EXE schedule MANIFEST 可用名额 待派ID1 待派ID2 ...`。只为 dispatch 中每个 ID 创建一个 sub agent（子智能体），各自使用对应 RUN 独立 process。子智能体数取 8、待派张数、宿主空位、硬件建议的最小值。与简单组并行，不串行试跑。已在运行的子智能体计入全批 8 个上限。剩余 queue 分轮重新采样和派发。见[批量处理](references/production.md#批量处理)。

不覆盖源图和已有成品。所有临时文件只放各自 RUN。所有使用者退出后再由协调者交付或 discard。成品为源图旁的 原名transparent.png，裁到 Alpha 大于零的范围，不缩放。核对 cleanup，保留未知文件。报告可点击的成品、实际限制和清理结果。