use super::*;
pub fn make_img(raw: &RgbaImage, bg: C) -> Img {
    Img {
        p: raw.pixels().map(|p| p.0).collect(),
        w: raw.width() as usize,
        h: raw.height() as usize,
        bg,
    }
}

fn median(a: Vec<P>) -> C {
    vec3(|k| {
        let mut ch: Vec<_> = a.iter().map(|p| p[k]).collect();
        ch.sort_unstable();
        let n = ch.len();
        if n == 0 {
            0.
        } else {
            (ch[n / 2] as f32 + ch[(n - 1) / 2] as f32) * 0.5
        }
    })
}
fn bins(a: &[P], step: u8) -> Vec<(usize, C)> {
    let mut counts = std::collections::BTreeMap::new();
    for p in a {
        *counts
            .entry([p[0] / step, p[1] / step, p[2] / step])
            .or_insert(0usize) += 1;
    }
    let mut sorted: Vec<_> = counts
        .into_iter()
        .map(|(color, n)| (n, color.map(|x| (x * step) as f32 + (step - 1) as f32 / 2.)))
        .collect();
    sorted.sort_by_key(|x| std::cmp::Reverse(x.0));
    sorted
}
fn colors(im: &Img, [x, y, r, d]: [usize; 4]) -> V {
    let stride = ((((r - x) * (d - y)) as f64 / 100000.).sqrt().ceil() as usize).max(1);
    let mut samples = vec![];
    for j in (y..d).step_by(stride) {
        for i in (x..r).step_by(stride) {
            let p = im.p[j * im.w + i];
            let v = sub(rgb(p), im.bg);
            if p[3] > 240 && dot(v, v) > 65. * 65. {
                samples.push(p)
            }
        }
    }
    let mut dirs = vec![];
    for (_, color) in bins(&samples, 16).into_iter().take(80) {
        let v = sub(color, im.bg);
        let n = dot(v, v).sqrt();
        if n < 40. {
            continue;
        }
        let u = v.map(|x| x / n);
        if dirs.iter().all(|&d| dot(u, d) < 0.985) {
            dirs.push(u)
        }
        if dirs.len() == 10 {
            break;
        }
    }
    let mut groups = vec![vec![]; dirs.len()];
    for &p in &samples {
        let v = sub(rgb(p), im.bg);
        if let Some((i, _)) = dirs
            .iter()
            .enumerate()
            .max_by(|a, b| dot(v, *a.1).total_cmp(&dot(v, *b.1)))
        {
            groups[i].push((dot(v, v).sqrt(), p))
        }
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    let mut inks = vec![];
    for mut g in groups.into_iter().take(3) {
        if g.len() < 8 || g.len() * 40 < samples.len() {
            continue;
        }
        g.sort_by(|a, b| a.0.total_cmp(&b.0));
        let high = g[((g.len() - 1) * 4).div_ceil(5)].0;
        inks.push(median(g.into_iter().filter(|x| x.0 >= high).map(|p| p.1).collect()).map(q))
    }
    json!(inks)
}
pub fn analyze(raw: &RgbaImage, dir: &Path) -> Result<V> {
    let (w, h) = raw.dimensions();
    let n = (w.min(h) / 100).max(1);
    let mut border = vec![];
    for j in 0..n {
        for x in 0..w {
            border.extend([raw[(x, j)].0, raw[(x, h - 1 - j)].0])
        }
        for y in 0..h {
            border.extend([raw[(j, y)].0, raw[(w - 1 - j, y)].0])
        }
    }
    border.retain(|p| p[3] >= 250);
    let center = bins(&border, 8).first().map(|p| p.1).unwrap_or([0.; 3]);
    let near = |p: P, c: C| sub(rgb(p), c).iter().all(|v| v.abs() <= 14.);
    let bg = median(
        border
            .iter()
            .copied()
            .filter(|&p| near(p, center))
            .collect(),
    );
    let confidence = if border.len() < 8 {
        0.
    } else {
        border.iter().filter(|p| near(**p, bg)).count() as f64 / border.len() as f64
    };
    let im = make_img(raw, bg);

    let scale = 144. / w.max(h) as f64;
    let (u, v) = (
        ((w as f64 * scale).round() as usize).max(1),
        ((h as f64 * scale).round() as usize).max(1),
    );
    let small = image::imageops::resize(
        raw,
        u as u32,
        v as u32,
        image::imageops::FilterType::CatmullRom,
    );
    let active: M = small
        .pixels()
        .map(|p| p[3] > 0 && sub(rgb(p.0), bg).iter().any(|d| d.abs() > 32.))
        .collect();
    let mut m: M = (0..u * v)
        .map(|i| {
            let (x, y) = (i % u, i / u);
            (y.saturating_sub(1)..=(y + 1).min(v - 1))
                .any(|j| (x.saturating_sub(1)..=(x + 1).min(u - 1)).any(|k| active[j * u + k]))
        })
        .collect();
    let mut boxes = vec![];
    for i in 0..m.len() {
        if m[i] {
            let comp = flood(&mut m, u, i);
            if comp.len() < 12 || comp.len() * 1000 < 3 * u * v {
                continue;
            }
            let mut b = [u, v, 0, 0];
            for &j in &comp {
                let x = j % u;
                let y = j / u;
                b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)]
            }
            boxes.push((
                comp.len(),
                [
                    b[0] * im.w / u,
                    b[1] * im.h / v,
                    (b[2] * im.w).div_ceil(u),
                    (b[3] * im.h).div_ceil(v),
                ],
            ))
        }
    }
    boxes.sort_by_key(|x| std::cmp::Reverse(*x));
    let mut proposed = json!({});
    let f = (1200. / w.max(h) as f64).min(1.);
    let vw = ((w as f64 * f).round() as u32).max(1);
    let vh = ((h as f64 * f).round() as u32).max(1);
    let mut view = image::imageops::resize(raw, vw, vh, image::imageops::FilterType::Triangle);
    let line = Rgba([228, 75, 78, 255]);
    let step = 50 * ((w.max(h) as f64 / 500.).round() as usize).max(1);
    for x in (0..w).step_by(step) {
        let pos = ((x as f64 * f) as u32).min(vw - 1);
        for y in 0..vh {
            view[(pos, y)] = line
        }
        if pos + 110 < vw && vh > 20 {
            ops::number(&mut view, pos + 2, 2, x as usize)
        }
    }
    for y in (step as u32..h).step_by(step) {
        let pos = ((y as f64 * f) as u32).min(vh - 1);
        for x in 0..vw {
            view[(x, pos)] = line
        }
        if pos + 19 < vh && vw > 110 {
            ops::number(&mut view, 2, pos + 2, y as usize)
        }
    }
    for (i, (_, b)) in boxes.iter().take(16).enumerate() {
        proposed[(i + 1).to_string()] = json!(b);
        let [l, t, r, d] = b.map(|x| (x as f64 * f) as u32);
        let c = Rgba([0, 202, 210, 255]);
        if r <= l || d <= t {
            continue;
        }
        for x in l..r {
            view[(x, t)] = c;
            view[(x, d - 1)] = c
        }
        for y in t..d {
            view[(l, y)] = c;
            view[(r - 1, y)] = c
        }
        if vw > 30 && vh > 17 {
            ops::number(&mut view, l.min(vw - 30), t.min(vh - 17), i + 1)
        }
    }
    save_new(&view, &dir.join("boxes.png"))?;
    let inks = colors(&im, [0, 0, im.w, im.h]);
    let mut warnings = Vec::new();
    let trans = im.p.iter().filter(|p| p[3] < 250).count() as f64 / im.p.len() as f64;
    if confidence < 0.65 {
        warnings.push("Low border confidence: measure background");
    }
    if trans > 0.01 {
        warnings.push("Existing alpha: identify former matte");
    }
    let mut fit = None;
    let sample = Img {
        p: im
            .p
            .iter()
            .step_by(im.p.len().div_ceil(100000))
            .filter(|p| p[3] > 240 && dot(sub(rgb(**p), bg), sub(rgb(**p), bg)) > 900.)
            .copied()
            .collect(),
        w: 1,
        h: 1,
        bg,
    };
    let mut output = vec![[0; 4]; sample.p.len()];
    if sample
        .ink(
            &mut output,
            &json!({"inks":inks,"noise_floor":0,"alpha_cutoff":0,"preserve_unmodeled":false}),
            None,
        )
        .is_ok()
        && !output.is_empty()
    {
        let mut errors: Vec<_> = sample
            .p
            .iter()
            .zip(output)
            .map(|(&p, o)| {
                let d = vec3(|k| {
                    p[k] as f32 - (o[k] as f32 * o[3] as f32 + bg[k] * (255. - o[3] as f32)) / 255.
                });
                (dot(d, d) / 3.).sqrt()
            })
            .collect();
        errors.sort_by(f32::total_cmp);
        fit = Some(errors[(errors.len() - 1) * 95 / 100]);
    } else {
        warnings.push("Check palette and use explicit ink samples")
    }
    let simple = fit.is_some_and(|x| x <= 14.);
    if !simple {
        warnings.push("Inspect continuous colors and photo regions")
    }

    Ok(
        json!({"size":[w,h],"background":bg.map(q),"confidence":confidence,"existing_alpha":trans,"warnings":warnings,"suggested_method":if simple{"inks"}else{"connected"},"recompose_p95":fit,"inks":inks,"boxes":proposed}),
    )
}
pub fn merge(a: &mut V, b: &V) {
    if let Some(obj) = b.as_object() {
        for (k, v) in obj {
            merge(&mut a[k], v)
        }
    } else {
        *a = b.clone()
    }
}
pub fn compile(mut p: V, state: &V, raw: &RgbaImage) -> Result<V> {
    let prof = p["profile"].as_str().context("profile")?.to_owned();
    ensure!(
        matches!(
            prof.as_str(),
            "flat" | "mixed" | "ct" | "subject" | "glow" | "fur"
        ) && text(&p["reason"]),
        "profile and source observation required"
    );
    ensure!(
        p.as_object().unwrap().keys().all(|k| matches!(
            k.as_str(),
            "profile"
                | "reason"
                | "regions"
                | "background"
                | "base"
                | "intent"
                | "detail_crop"
                | "pocket_filter"
        )),
        "unknown recipe field"
    );
    if p["intent"].is_null() {
        p["intent"] = json!("exterior_background")
    }
    ensure!(matches!(
        p["intent"].as_str(),
        Some("exterior_background" | "clean_cutout" | "all_background_color")
    ));
    let b = &state["brief"];
    let mut bg = json!({"known_points":[],"tolerance":16});
    if !p["background"].is_null() {
        merge(&mut bg, &p["background"])
    }
    let mut im = make_img(raw, col(&b["background"])?);
    if bg["rgb"].is_null() {
        let pts = arr(&bg["known_points"])?;
        if pts.is_empty() {
            ensure!(
                num(b, "confidence", 0.) >= 0.65 && num(b, "existing_alpha", 1.) <= 0.01,
                "measure background"
            );
            bg["rgb"] = b["background"].clone()
        } else {
            let mut xs = vec![];
            for pt in pts {
                let (x, y) = im.pt(pt)?;
                let px = im.p[y * im.w + x];
                ensure!(px[3] == 255);
                let mut patch = vec![];
                for j in y.saturating_sub(2)..im.h.min(y + 3) {
                    for i in x.saturating_sub(2)..im.w.min(x + 3) {
                        let q = im.p[j * im.w + i];
                        if q[3] == 255 {
                            patch.push(q)
                        }
                    }
                }
                let v = median(patch).map(q);
                xs.push([v[0], v[1], v[2], 255])
            }
            bg["rgb"] = json!(median(xs).map(q))
        }
    }
    im.bg = col(&bg["rgb"])?;
    p["background"] = bg;
    let base = &mut p["base"];
    if base["method"].is_null() {
        base["method"] = json!(match prof.as_str() {
            "flat" => "inks",
            "mixed" | "subject" => "connected",
            _ => "transparent",
        })
    }
    if base["method"] == "inks" && base["inks"].is_null() {
        base["inks"] = colors(&im, [0, 0, im.w, im.h])
    }
    ensure!(prof != "fur" || base["method"] == "transparent");
    if p["regions"].is_null() {
        p["regions"] = json!([])
    }
    let rs = p["regions"].as_array_mut().context("regions array")?;
    ensure!(prof == "flat" || !rs.is_empty(), "missing subject");
    let mut ids = std::collections::HashSet::new();
    for (i, r) in rs.iter_mut().enumerate() {
        ensure!(
            r.as_object()
                .context("region object")?
                .keys()
                .all(|k| matches!(
                    k.as_str(),
                    "id" | "kind"
                        | "priority"
                        | "selector"
                        | "box_id"
                        | "box"
                        | "positive"
                        | "negative"
                        | "targets"
                        | "edge"
                        | "matting"
                        | "inks"
                        | "settings"
                        | "around"
                        | "radius"
                        | "inner_width"
                        | "min_chroma"
                        | "noise_floor"
                        | "reason"
                )),
            "unknown region field"
        );
        if r["id"].is_null() {
            r["id"] = json!(format!("region_{}", i + 1))
        }
        let id = r["id"].as_str().context("id")?.to_string();
        ensure!(
            !id.is_empty()
                && !matches!(id.as_str(), "base" | "background" | "pockets")
                && ids.insert(id),
            "duplicate/reserved id"
        );
        if r["kind"].is_null() {
            ensure!(prof != "flat");
            r["kind"] = json!(if prof == "fur" {
                "fur"
            } else {
                "opaque_subject"
            })
        }
        let k = r["kind"].as_str().context("kind")?.to_string();
        if r["priority"].is_null() {
            r["priority"] = json!(match k.as_str() {
                "ink" => 10,
                "glow" => 30,
                _ => 20,
            })
        }
        if k == "glow" && r["radius"].is_null() {
            r["radius"] =
                json!(((im.w.min(im.h) as f64 * 0.1).round_ties_even() as usize).clamp(35, 128))
        }
        if k == "glow" {
            ensure!(
                (1.0..=128.).contains(&num(r, "radius", 35.))
                    && (1.0..=128.).contains(&num(r, "inner_width", 5.))
                    && (0.0..1.).contains(&num(r, "noise_floor", 0.01)),
                "invalid glow settings"
            );
        }
        if !r["around"].is_null() {
            ensure!(k == "glow");
            continue;
        }
        if !r["box_id"].is_null() {
            ensure!(
                r["selector"].is_null() && r["box"].is_null() && r["targets"].is_null(),
                "choose box_id or explicit scope"
            );
            let id = r["box_id"]
                .as_str()
                .map(str::to_string)
                .unwrap_or(r["box_id"].to_string());
            ensure!(!b["boxes"][&id].is_null());
            r["box"] = b["boxes"][id].clone()
        }
        if r["selector"].is_null() {
            if !r["targets"].is_null() {
                r["selector"] = json!({"backend":"mobilesam","targets":r["targets"]})
            } else if matches!(k.as_str(), "opaque_subject" | "panel" | "fur") {
                ensure!(
                    !r["box"].is_null() || r["positive"].is_array(),
                    "missing prompt"
                );
                r["selector"] = json!({"backend":"mobilesam","targets":[{"box":r["box"],"positive":r["positive"],"negative":r["negative"]}]})
            } else {
                ensure!(r["box"].is_array());
                r["selector"] = json!({"backend":"box","box":r["box"]})
            }
        }
        for key in ["box_id", "box", "targets", "positive", "negative"] {
            r.as_object_mut().unwrap().remove(key);
        }
        let s = &mut r["selector"];
        if s["backend"] == "mobilesam" {
            if s["expected_instances"].is_null() {
                s["expected_instances"] = json!(arr(&s["targets"])?.len())
            }
            if prof == "ct" && k == "opaque_subject" {
                for (a, v) in [
                    ("fill_holes", json!(true)),
                    ("refine_outline", json!("contrast_component")),
                    ("contrast_threshold", json!(30)),
                ] {
                    if s[a].is_null() {
                        s[a] = v
                    }
                }
            }
        }
        if matches!(k.as_str(), "ink" | "remove" | "cutout") {
            ensure!(s["backend"] != "all", "explicit local scope required")
        }
        if s["backend"] == "box" {
            ensure!(s["box"].is_array());
            im.rect(&s["box"])?;
        }
        if k == "ink" && r["inks"].is_null() {
            ensure!(r["selector"]["backend"] == "box");
            r["inks"] = colors(&im, im.rect(&r["selector"]["box"])?)
        }
        if matches!(k.as_str(), "remove" | "cutout") {
            ensure!(text(&r["reason"]), "removal reason required")
        }
    }
    let has = |k: &str| rs.iter().any(|r| r["kind"] == k);
    ensure!(
        prof != "glow" || (has("opaque_subject") && has("glow")),
        "glow needs separate surface and fade"
    );
    ensure!(prof != "fur" || has("fur"));
    p["source_sha256"] = state["hash"].clone();
    Ok(p)
}
