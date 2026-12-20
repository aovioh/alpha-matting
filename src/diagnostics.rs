use super::*;
include!("sheet.rs");
pub fn edge_box(im: &RgbaImage, requested: &V) -> Result<[u32; 4]> {
    let (w, h) = im.dimensions();
    if !requested.is_null() {
        let [x, y, a, b]: [u32; 4] = serde_json::from_value(requested.clone())?;
        ensure!(x < w && y < h && a > 0 && b > 0 && a <= w - x && b <= h - y);
        return Ok([x, y, a, b]);
    }
    let (a, b) = (w.min(360), h.min(280));
    let mut best = (0, w / 2, h / 2);
    for (x, y, p) in im.enumerate_pixels() {
        if x == 0 || y == 0 {
            continue;
        }
        let opacity = p[3];
        let score = opacity.abs_diff(im[(x - 1, y)][3]) as u32
            + opacity.abs_diff(im[(x, y - 1)][3]) as u32
            + if (1..255).contains(&opacity) { 200 } else { 0 };
        if score > best.0 {
            best = (score, x, y)
        }
    }
    Ok([
        best.1.saturating_sub(a / 2).min(w - a),
        best.2.saturating_sub(b / 2).min(h - b),
        a,
        b,
    ])
}
fn on(p: Rgba<u8>, b: [u8; 3]) -> Rgba<u8> {
    let a = p[3] as u32;
    Rgba(std::array::from_fn(|i| {
        if i == 3 {
            255
        } else {
            ((p[i] as u32 * a + b[i] as u32 * (255 - a) + 127) / 255) as u8
        }
    }))
}
pub fn detail(
    raw: &RgbaImage,
    im: &RgbaImage,
    old: Option<&RgbaImage>,
    [x, y, w, h]: [u32; 4],
    file: &Path,
) -> Result<()> {
    ensure!(w as u64 * h as u64 <= 16_000_000, "crop too large");
    let frame = RgbaImage::from_fn(w * 5, h * if old.is_some() { 2 } else { 1 }, |i, j| {
        let pos = (x + i % w, y + j % h);
        let p = if j < h {
            old.unwrap_or(im)[pos]
        } else {
            im[pos]
        };
        match i / w {
            0 => raw[pos],
            1 => on(p, [255; 3]),
            2 => on(p, [22; 3]),
            3 => on(p, [45, 121, 126]),
            _ => Rgba([p[3], p[3], p[3], 255]),
        }
    });
    save_new(&frame, file)
}
pub fn compare(raw: &RgbaImage, old: &RgbaImage, new: &RgbaImage, dir: &Path) -> Result<V> {
    let mut changed = 0usize;
    let mut loss = 0;
    let mut gain = 0;
    let mut max = 0;
    let mut pos = (0, 0);
    let delta = RgbaImage::from_fn(raw.width(), raw.height(), |x, y| {
        let (a, b) = (old[(x, y)], new[(x, y)]);
        if a != b {
            changed += 1
        }
        let d = a[3].abs_diff(b[3]);
        if a[3] > b[3] {
            loss += 1
        } else if a[3] < b[3] {
            gain += 1
        }
        let vis = on(a, [255; 3]);
        let next = on(b, [255; 3]);
        let mag = (0..3)
            .map(|k| vis[k].abs_diff(next[k]))
            .max()
            .unwrap()
            .max(d);
        if mag > max {
            max = mag;
            pos = (x, y)
        }
        Rgba([
            a[3].saturating_sub(b[3]).saturating_mul(4),
            b[3].saturating_sub(a[3]).saturating_mul(4),
            mag,
            255,
        ])
    });
    save_new(&delta, &dir.join("delta.png"))?;
    let (w, h) = (raw.width().min(360), raw.height().min(280));
    let rect = [
        pos.0.saturating_sub(w / 2).min(raw.width() - w),
        pos.1.saturating_sub(h / 2).min(raw.height() - h),
        w,
        h,
    ];
    detail(raw, new, Some(old), rect, &dir.join("comparison.png"))?;
    Ok(json!({"changed":changed,"lost_alpha":loss,"gained_alpha":gain,"detail":rect}))
}
pub fn layer(run: &Path, dir: &Path, id: &str) -> Result<V> {
    let report = load(&dir.join("report.json"))?;
    let layer = &report["layers"][id];
    ensure!(layer.is_object(), "unknown region");
    let src = open(&dir.join("candidate.png"))?;
    let (w, h) = src.dimensions();
    let im = make_img(&src, [0.; 3]);
    let field = |k: &str| -> Result<&str> {
        let v = layer[k].as_str().context("missing layer field")?;
        ensure!(v.len() == 64 && v.bytes().all(|c| c.is_ascii_hexdigit()));
        Ok(v)
    };
    let p = run.join(format!("cache-{}.png", field("patch")?));
    ensure!(hash(&p)? == fs::read_to_string(p.with_extension("png.sha"))?);
    let mut result = json!({"patch":p,"metrics":layer});
    let plan = load(&dir.join("plan.json"))?;
    let state = load(&run.join("state.json"))?;
    let source = open(Path::new(
        state["source"].as_str().context("missing source")?,
    ))?;
    let patch = open(&p)?;

    if id != "base" {
        let mask = pipeline::get_mask(&im, run, field("mask")?)?;
        let core = pipeline::get_mask(&im, run, field("core")?)?;
        let support = pipeline::get_mask(&im, run, field("support")?)?;
        let bg = col(&plan["background"]["rgb"])?;
        let tol = num(&plan["background"], "tolerance", 16.) as f32;
        let mut interior: M = source
            .pixels()
            .map(|p| p[3] > 0 && sub(rgb(p.0), bg).iter().any(|d| d.abs() > tol))
            .collect();
        holes(&mut interior, w as usize);
        let exterior: M = interior.iter().map(|b| !*b).collect();
        let band = morph(&exterior, w as usize, 2, true);
        let mut boundary = RgbaImage::new(900, 600);
        let edge = morph(&mask, w as usize, 1, false);
        let mut positions = vec![];
        for i in 0..mask.len() {
            if mask[i] && !edge[i] {
                positions.push((i % w as usize, i / w as usize))
            }
        }
        if !positions.is_empty() {
            for k in 0..4 {
                let &(x, y) = positions
                    .iter()
                    .min_by_key(|&&(x, y)| match k {
                        0 => (y, x.abs_diff(w as usize / 2)),
                        1 => (h as usize - y, x.abs_diff(w as usize / 2)),
                        2 => (x, y.abs_diff(h as usize / 2)),
                        _ => (w as usize - x, y.abs_diff(h as usize / 2)),
                    })
                    .unwrap();
                let u = w.min(150);
                let v = h.min(150);
                let x = (x as u32).saturating_sub(u / 2).min(w - u);
                let y = (y as u32).saturating_sub(v / 2).min(h - v);
                for i in 0..u {
                    for j in 0..v {
                        let pos = (x + i, y + j);
                        let p = patch[pos];
                        let idx = (pos.1 * w + pos.0) as usize;
                        let val = if core[idx] {
                            255
                        } else if support[idx] {
                            128
                        } else {
                            0
                        };
                        let row = [
                            source[pos],
                            Rgba([val, val, val, 255]),
                            on(p, [255; 3]),
                            on(p, [45, 121, 126]),
                            on(src[pos], [255; 3]),
                            on(src[pos], [45, 121, 126]),
                        ];
                        for (c, &color) in row.iter().enumerate() {
                            boundary[(c as u32 * 150 + i, k * 150 + j)] = color
                        }
                    }
                }
            }
            let path = dir.join(format!("detail-{}.png", stamp()));
            save_new(&boundary, &path)?;
            result["boundary"] = json!(path);
        }
        for name in ["mask", "trimap", "adjacency"] {
            let path = dir.join(format!("{}-{}.png", name, stamp()));
            let data = image::GrayImage::from_fn(w, h, |x, y| {
                let i = (y * w + x) as usize;
                image::Luma([if name == "mask" {
                    mask[i] as u8 * 255
                } else if name == "adjacency" {
                    (support[i] && band[i]) as u8 * 255
                } else if core[i] {
                    255
                } else if support[i] {
                    128
                } else {
                    0
                }])
            });
            data.save(&path)?;
            result[name] = json!(path);
        }
    }
    Ok(result)
}

pub fn changed_edges(raw: &RgbaImage, prev: &RgbaImage, new: &RgbaImage, dir: &Path) -> Result<()> {
    let (w, h) = raw.dimensions();
    let mut changed: M = raw
        .pixels()
        .enumerate()
        .map(|(i, _)| {
            let xy = (i as u32 % w, i as u32 / w);
            prev[xy] != new[xy]
        })
        .collect();
    let mut regions = vec![];
    for i in 0..changed.len() {
        if changed[i] {
            let comp = flood(&mut changed, w as usize, i);
            regions.push((comp.len(), i as u32));
        }
    }
    regions.sort_unstable_by(|a, b| b.cmp(a));
    let u = w.min(140);
    let v = h.min(110);
    let mut page = RgbaImage::new(5 * u, v * regions.len().clamp(1, 10) as u32);
    for (row, &(_, idx)) in regions.iter().take(10).enumerate() {
        let x = (idx % w).saturating_sub(u / 2).min(w - u);
        let y = (idx / w).saturating_sub(v / 2).min(h - v);
        for i in 0..u {
            for j in 0..v {
                let pos = (x + i, y + j);
                let a = prev[pos];
                let b = new[pos];
                for (k, &c) in [
                    raw[pos],
                    on(a, [255; 3]),
                    on(b, [255; 3]),
                    on(a, [45, 121, 126]),
                    on(b, [45, 121, 126]),
                ]
                .iter()
                .enumerate()
                {
                    page[(i + k as u32 * u, j + row as u32 * v)] = c
                }
            }
        }
    }
    save_new(&page, &dir.join("pocket_edges.png"))
}
