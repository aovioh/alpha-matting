# 原生工作流

所有命令前加 EXE。路径含空格时加引号。单图配方和审核文件名相对 RUN，UTF-8 无 BOM。inspect RUN 查看原图信息和记录，status RUN 只返回当前状态。只有核对后的原图可声明 --source-viewed。仪表读数和模型评分不代表设计意图。

## 配方

recipe.json 的最小形式为 `{"profile":"flat","reason":"填写实际依据"}`。intent 默认为 exterior_background。用户确实要去掉全部同色像素时标记 all_background_color，旧透明图修复用 clean_cutout。意图用于记录，具体选区与算法仍由你决定。已有透明图优先找同尺寸原稿。

- background 可填 rgb（RGB 数组或十六进制颜色）、known_points（真实不透明底色坐标）和 tolerance。若置信度低于 0.65 或已有透明超过 1%，必须明确底色或点位。查看 brief.warnings、颜色和原图。近共线的颜料需要分区。
- base.method 对 flat 默认 inks，可用 base.inks 指定一至三种实际颜料，取实体内部颜色。subject 和 mixed 默认 connected，保留封闭暗部，文字另用局部 ink。其余默认 transparent。detail_crop 为 [x,y,width,height]。
- regions 每项有 id、kind、priority、selector。id 建议使用简短唯一名称。底层与背景保留名 base、background；pockets 用于修订。默认先 ink，再主体，再 glow。mask 运算依赖的输入层必须先执行。
- 可简写 box_id 或 box（[x0,y0,x1,y1]，右下不含），核对编号框再使用。主体可加 positive、negative 点列或用 targets 分别指定多物体。主体框作为 SAM 提示。局部 ink 框只限定反算范围，inks 可显式给出，局部设置放 settings。remove 和 cutout 必须有 reason。
- subject、mixed、ct、glow 的普通区域默认 opaque_subject，edge.width 默认 3，edge.outward 默认 1。ct 自动填洞并用原图对比度细化轮廓，阈值默认 30。逐个检查，不可接受目标遗漏或重复。
- glow 至少有一个 opaque_subject 和一个 kind 为 glow 的独立区域，后者以 around 引用表面 id。radius 默认短边 10%，限 35 至 128 像素。inner_width、min_chroma、noise_floor 根据实际交界调整。
- fur 必须以 transparent 起步，至少一个 fur 区域，其他文字另加 ink。matting 内设置 inner_width、outer_width、background_noise、solve_long_side、max_iterations、solver_tolerance。原生版每级上限 500，达标即停。收敛不等于边缘正确，见[毛发诊断](diagnosis.md#fur-matting)。
- 高级 selector.backend 支持 box、mobilesam（targets、expected_instances）、mask（path 为 RUN 内同尺寸不透明灰度 PNG）、adjacent（可带 radius、box）、all、op 和 pockets。显式蒙版由创建者清理。禁止默认把整图当文字或挖孔范围。
- kind 为 mask 时只保存选区。protect 原样锁定，remove 硬清除，cutout 清除并去边色。组合选区可写 `{"backend":"op","op":"subtract","inputs":["a","b"]}`。union、intersect、subtract 至少两个输入。dilate、erode 单输入，radius 为 1 到 512。需要挖孔时预先留出修边带，不可覆盖锁定区域。

## 局部修订

1. 读[诊断方法](diagnosis.md)。观察同坐标的原图和输出。detail RUN X Y W H 返回原图、白、黑、青底、Alpha。details RUN ID 返回独立 patch、mask、trimap、adjacency 和四边 boundary。白色为保护核心，灰色为处理范围，黑色为范围外。边界图逐行显示上、下、左、右，列为原图、保护范围、单层白底和青底、合成白底和青底。全图 alpha.png 与 report.json 在 evidence 目录。
2. 复用入口审核格式，decision 改为 revise，增加 failed_regions 数组，列出实际出错的区域 id 或 base、background、pockets。notes 记录现象、依据、预计改善和代价。执行 decide RUN review.json。只有 needs_revision 才能改。
3. 在 RUN/changes.json 按失败 ID 写稀疏改动。例如 `{"region_id":{"edge":{"width":2}}}` 只展示结构，数值由诊断决定。单目标可直接改 box、positive、negative，多目标改 selector.targets 整组。执行 revise RUN changes.json。检查返回的 reuse，依赖变动的区域需重算。数值异常时不能 pass。若整套分层假设不成立，说明原因再重新规划，不能靠重启规避两次上限。
4. 每次重新查看 review.png、edge.png、comparison.png 和 delta.png。前后对照上旧下新，差异图红色代表透明度降低，绿色增加，蓝色代表可见变化强度。必要时 compare RUN X Y W H。viewed 增加 comparison，notes 说明原来预测是否成立和有无真实细节损失。最多版本 3。无法解决时声明 blocked 并报告限制。

### 镂空

对疑似封闭底色用 pockets RUN [页码]，看编号图和原图。每页 16 项，紫色表示候选，绝不按编号自动清空。初始配方可用 pocket_filter 的 box、min_area、max_area 限制显示。审核 revise 时点名 pockets，随后 changes.json 写 `{"pockets":{"ids":[2],"token":"本次返回值","reason":"实际观察依据","board_viewed":true}}`。只选亲眼核实的 ID。旧底色与旧编号不能混用。此修订也占用一次机会。查看 pocket_edges.png（原图、前后白底、前后青底）和全部相关位置，后续通过前 viewed 增加 pocket_edges。

## 批量处理

- 先运行 batch-sheet，查看全部原图页。简单图沿用集中处理。复杂图在每轮派发前，取宿主已确认可用子智能体数与 8 减去本批在途子智能体数的较小值 H。不可将未知空位当成 8。宿主不提供空位时不猜测，由协调者自行处理或用宿主确认可用的额度。
- `schedule MANIFEST H ID ...` 只传尚未分派的复杂图编号，不传在途或已处理任务。按 dispatch 数组逐一派发，无须手改状态。程序已给相应 RUN 写入 threads_per_process，独立 process 和 revise 会自动读取。下一轮对 queue 重测。若资源紧张返回 0，先等待已有任务完成或负载降低，避免循环空转。宿主无子智能体能力时由协调者处理。禁止对同一张图重复提交。仅查看估算可用 recommend 待派数 H，实际调度需用 schedule。
- 硬件建议来自 250 毫秒 CPU 采样与可用物理内存，按约 4 个空闲逻辑处理器分配一个计算任务。预留 1024 MiB，每个任务估算至少 1280 MiB，并按本轮最大原图像素数提高预算。实际峰值随图像与分层复杂度变化。内存是估计值，不是系统强制预留。

- batch-sheet 返回原图 pages、jobs 与 manifest。看过各页后，立即分配复杂图并启动简单组。编号不清楚时查看单图。首个 RUN 持有联系表，必须最后清理。
- 在首个 RUN 写 picks.json，格式为 `{"workers":2,"items":{"1":"原图观察与保留目标","3":{"profile":"flat","reason":"实际观察"}}}`。执行 batch-flat MANIFEST PICKS完整路径 --source-viewed。结合机器内存限制 workers，所有子任务总数最多 8。失败项单独随访。打开所有返回的审核 pages，内容太小则打开该项 evidence 中完整文件或 detail。
- 写 batch-review.json，格式为 `{"viewed":["light","dark","color","alpha","region_overlay","edge_detail"],"items":{"1":{"revision":1,"decision":"defer","notes":"需看原尺寸"}}}`。每个显示的 ID 必须有独立结论和实际依据。执行 batch-decide 审核页MANIFEST 审核JSON完整路径。pass、revise、blocked 同单图，defer 留待单图继续。过期页面必须回到当前单图重新审核。
- 复杂图由子智能体各自看原图、拟配方、审自己的结果。仅在需要节省内存且已有多份 SAM 配方时，协调者可选用共享模式，执行 batch-sam 原图MANIFEST SAM配方完整路径 --source-viewed。sam-picks.json 结构同 picks，items 值为完整非 flat 配方。按批次复用模型，权重按需加载，批次结束释放。可分组提交已就绪的任务，勿等待首张试跑。未分组的用 process。禁止两路重复处理同一 RUN。
- 所有 decide 只记录结论。协调者确认 status、证据和停写状态后逐项 finish RUN，首项最后。明确要求另名时 start IMAGE --candidate-only，交付 finish RUN 文件名.png。仅限同目录，禁止覆盖。放弃任务用 discard RUN。只清理由本任务创建的文件，报告残留。