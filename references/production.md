# Production facade

Use `scripts/workflow.py`; no source-code reading is needed. Commands below follow the same Windows prefix:

```text
powershell -NoProfile -ExecutionPolicy Bypass -File <skill>/scripts/launch.ps1 exec --profile basic workflow.py
```

Append one action below. A coordinator can resolve the shared runtime once with `launch.ps1 ensure` and give workers its returned interpreter/environment; workers then run `SELECTED_PYTHON -B <skill>/scripts/workflow.py ...` directly. Inherit `SBE_RUNTIME_CHILD`, `SBE_RUNTIME_TAG`, `SBE_RUNTIME_PROFILE`, `SBE_RUNTIME_PATHS`, and `SBE_SKILL_ROOT`; these avoid repeated discovery. No per-worker installs. Facade sets the owned run's temporary environment.

## Starting a task

`start INPUT` prepares and analyzes one image. For multiple images use the numbered route below. The original `batch INPUT1 INPUT2 ...` still prepares jobs for independent per-image inspection. Both routes check input/output collisions. `--candidate-only` permits explicitly requested comparisons with an alternate output name.

`inspect --run RUN` returns source size, clean source, optional numbered boxes and proposed matte/palette. Existing alpha or low border confidence requires a measured former matte or known opaque background points.

## Batch commands

1. `batch-sheet INPUT1 INPUT2 ...` returns source pages and numbered jobs. View every source. When unclear, open it individually. Give complex images to independent workers immediately; do not wait for the flat group. For 2–8 jobs that actually need SAM, the coordinator runs `launch.ps1 exec --profile basic sam_batch.py start --runs RUN1 RUN2 ...` once. Pass the existing run paths to workers. Keep the first registered run until inference finishes, then `sam_batch.py stop --runs RUN1` before cleanup. Registration is lazy; fully cached jobs do not need model loading.
2. For visually confirmed flat IDs run `batch-flat --run SHEET_RUN --source-viewed --pick 1 "observation for 1" --pick 3 "observation for 3" --workers N`. Set N within the batch's remaining worker slots and RAM. Start this call alongside complex jobs. Coordinate the source sheet owner's cleanup until selections are submitted.
3. Open the returned candidate pages. Each ID has background composites, alpha, region overview and an edge sample. Use `expand-flat --run MEMBER_RUN` to generate full individual evidence for small or missing details. Submit one decision and actual observation per displayed ID: `batch-decide --run REVIEW_RUN --item 1 pass "observed features" --item 3 defer "needs full-size inspection" --viewed light dark color alpha region_overlay edge_detail`. Only explicitly passed IDs publish. Deferred jobs keep their own run for individual review; use `revise` for a diagnosed flat-base defect or `blocked` for an unresolved case. When a reviewed sheet has become stale, inspect current individual candidates.

## Compact recipe

For plain lettering use `process --run RUN --source-viewed --flat-reason "specific observation"` directly. Otherwise write `RUN/recipe.json` as UTF-8 without BOM. Flat example:

```json
{"profile":"flat","reason":"已查看原图：纯黑底上只有米白色平面文字，没有照片或需要保留的黑色主体"}
```

Preserve the source's ivory/tinted pigment; proposed inks can be overridden using `base.inks`. Default intent is `exterior_background`; use `all_background_color` only when every occurrence of that color should be removed, or `clean_cutout` for existing-alpha repair.

In `reason`, briefly identify what must survive and why the method fits the source, rather than only naming the object. Check whether each region's scope also contains pixels needing a different treatment. If scopes overlap or the interpretation is uncertain, read [diagnosis.md](diagnosis.md) before choosing the composition; a region name or priority does not establish semantic pixel ownership. These observations use existing fields, not new recipe keys.

For regional work add `regions` to the recipe. Each region has an `id`, its treatment (`kind` when the profile does not imply it), and a scope taken from the current image. An observed subject can use `box_id` or `box:[x0,y0,x1,y1]` plus optional `positive` / `negative` point lists. An ink region can use its own box and sampled `inks`.

`subject`/`mixed` default to a conservative `connected` base. Put **all** lettering that needs counters/edge cleaning into scoped ink regions; opaque/panel regions preserve photographic interiors. After checking the numbered coordinate view, `"box_id":"2"` substitutes the corresponding proposed box in source coordinates. Use an explicit box or points if the proposal merges or misses objects. A rectangle is an ink scope or SAM prompt, not a rectangular opaque restore.

For `fur`, mark the observed subject with a box or points. The facade selects a transparent base. Add nearby lettering as explicit `kind:"ink"` regions. Optional `matting` belongs to the fur region; use [matting diagnostics](diagnosis.md#fur-matting) only when adjusting it.

Other profile recipes:

- `glow`: transparent base, at least one `opaque_subject` surface and one `{"id":"fade","kind":"glow","around":"surface"}`. Surface has its own tight box/points. Optional glow `radius`, `inner_width`, `min_chroma`, `noise_floor` use source-pixel calibration; radius defaults to 10% of the shorter source side, bounded to 35..128 pixels, to scale the search area with the image; the other defaults are renderer defaults.
- `ct`: transparent base; declare each scan as its own region/box or provide `targets:[{"box":[...],"positive":[...]}]` for a region. Defaults apply `fill_holes:true`, `refine_outline:"contrast_component"`, threshold 30; this threshold is a starting point, not universal. Inspect every slice. Target count must equal expected instances; never silently drop scans.
- `subject`: declare subject boxes/points, usually one region. Internal black/white remain opaque. Continuous edges use existing local dematting.
- `flat`: limited-color typography/halftones, no model call. An opaque darker pigment collinear with a brighter ink needs its own scoped region/palette; adding both to one global fit cannot resolve that ambiguity.

Advanced per-region fields pass through: `selector`, `edge`, `matting`, `settings`, `priority`, `inks`, `reason`. Direct selector supports original-pixel `box`, owned `mask`, `adjacent`, or `mobilesam` targets. Regional ink/remove require explicit scopes. An explicit remove also needs a semantic reason. For MobileSAM use one target per intended object. A mask must be run-owned and aligned to the oriented source. For adjacent selection, scope the exterior band with a box when needed. Default IDs are `region_1` etc.; short explicit IDs make failed-region edits easier.

Recipe top-level overrides: `background` (rgb/known_points/tolerance), `base`, `detail_crop:[x,y,width,height]`. Defaults, hashes, dimensions, branch and revision links are generated; do not copy these from another image.

## Process and review

```text
process --run RUN --recipe RUN/recipe.json --source-viewed
status --run RUN
```

`--source-viewed` is an explicit assertion of actual viewing, not permission to skip it. Output is compact: status, errors, warnings, candidate and evidence paths. Evidence names are relative to evidence_directory; join that directory with each name when opening an image. Full renderer diagnostics remain in the run. On any numerical error, inspect its named region before visual approval.

Open `evidence.structure` first for the combined review board. It includes the source, light/dark/color composites, alpha, regions and an edge sample. When a critical location is missing or too small, inspect the underlying `overview`, `full_alpha`, `edge_detail`, or request specific detail. `details --run RUN --crop X Y W H` returns original/light/color at native resolution. `details --run RUN --region ID` expands a protected region's four boundary views. Inspect each separate instance in a grouped region and source-matched faint edges before passing.

After actual inspection:

```text
decide --run RUN --revision REV --decision pass --notes "具体可核对的视觉观察" --viewed light dark color alpha region_overlay edge_detail
review --run RUN --decision revise --notes "标题黑边仍在，主体正确" --viewed light dark color alpha region_overlay edge_detail --failed title
```

Single-image `decide pass` publishes and cleans in that call. Batch workers add `--worker` or use `review` to record approval for the coordinator. Separate `review` / `finish` remain available.

Do not write hashes, evidence JSON or pass flags manually. The facade binds the supplied observations to the exact candidate. A new numerical failure or changed candidate invalidates approval. `blocked` records an unresolved case.

The `viewed` list and `--source-viewed` are caller assertions, not proof of inspection. In review `notes`, identify actual preserved features and any remaining defect; after a revision, also state whether the predicted improvement occurred and what source detail changed. Equal hashes, an error-free report, and fewer visible artifacts do not by themselves establish visual correctness. The current tool does not automatically perform these semantic comparisons.

## Numbered pocket review

Use only for a retained enclosed area whose background-colored pixels may be a real hole. With the same launcher prefix, run `pockets.py list --run RUN --revision REV` using the layered runtime and open its numbered board alongside the current candidate. If no intended hole is listed, keep it for individual diagnosis. When the source confirms removal, run `pockets.py patch --run RUN --revision REV --ids 2 5 --notes "why these IDs are exterior" --board-viewed --viewed light dark color alpha region_overlay edge_detail`, substituting the actual IDs. It creates a new, unapproved revision. Check the changed edge board against the source, inspect the updated composites and include `pocket_edges` in the next review's `--viewed`. Omitted, uncertain and protected regions are not instructions to remove anything. Pocket edits count toward the same two-revision limit.

## Local correction

Before changing parameters, use [diagnosis.md](diagnosis.md): localize the symptom, inspect its source counterpart and processing scope, and choose a small change that tests an explanation. Pick the failing region from that diagnosis, not automatically from whichever parameter is easiest to change. If interacting regions caused the defect, review and name the relevant regions together.

Write only the diagnosed changes to `RUN/changes.json`, keyed by IDs from the review. Values must follow the current source and the predicted effect; no universal "cleaner edge" adjustment is implied. Example of the file's structure only:

```json
{"region_id":{"selector":{"box":[100,100,500,400]}}}
```

The sample box is illustrative. Use this edit only for an existing box selector when the evidence identifies an incorrect scope. For MobileSAM prompts, use the target editing form below instead.

```text
revise --run RUN --changes RUN/changes.json
```

For a single SAM target, `{"region_id":{"box":[...],"positive":[[...]],"negative":[[...]]}}` updates its prompt. For multiple targets, edit `selector.targets` explicitly. `base`/`background` changes must be named as failed in the review. All unfailed regions stay unchanged; valid cached SAM predictions, image features and layer patches are reused. Changed/invalid caches are recomputed. At most two revisions, each followed by real visual review; no blind whole-image morphology.

Compare the same crop and backgrounds before/after each revision. Keep or revert the change according to evidence, including loss of intended faint detail, color or structure. A smaller retained area is neither automatically better nor automatically wrong. If the first semantic plan was fundamentally wrong (new/missing layer types), explain the failed assumption before starting a new owned run; do not restart merely to evade the two-revision limit. At the limit, report unresolved defects instead of relaxing approval.

## Coordinator publication

Workers return `run`, decision and exceptions; the coordinator checks `status` and review/evidence. Once no worker is reading/writing the run:

```text
finish --run RUN
finish --run RUN --output-name explicit-requested-alternative.png
discard --run RUN
```

`finish` requires recorded exact-hash visual approval and zero numerical errors. The reviewed candidate stays on the full source canvas. Publication derives the final PNG by trimming all four fully transparent outer margins to the alpha>0 bounding box, without padding, resampling or removing faint alpha=1 pixels; it verifies the retained pixels against that exact crop and reports original size/crop box/final size. It then cleans only the owned run and removes the parent `.tmp` directory itself when empty. `discard` uses the same cleanup without publication. Never purge active workers or unknown entries to force `.tmp` removal; report remaining entries or a directory-removal error. Source changes, collisions and linked paths stop publication. Existing low-level CLIs use the same publication behavior.
