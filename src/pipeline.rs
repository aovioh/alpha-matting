use super::*;
type Layer = (Vec<P>, M, M);
fn picture(im: &Img, p: &[P]) -> RgbaImage {
    RgbaImage::from_fn(im.w as u32, im.h as u32, |x, y| {
        Rgba(p[y as usize * im.w + x as usize])
    })
}
fn key(v: V) -> String {
    format!("{:x}", Sha256::digest(v.to_string()))
}
pub fn cache(
    run: &Path,
    key: &str,
    ext: &str,
    make: impl FnOnce() -> Result<Vec<u8>>,
) -> Result<(Vec<u8>, bool)> {
    let f = run.join(format!("cache-{key}.{ext}"));
    let digest = f.with_extension(format!("{ext}.sha"));
    if let (Ok(bytes), Ok(check)) = (fs::read(&f), fs::read_to_string(&digest)) {
        if check == format!("{:x}", Sha256::digest(&bytes)) {
            return Ok((bytes, true));
        }
    }
    let bytes = make()?;
    for p in [&f, &digest] {
        if p.try_exists()? {
            ensure!(p.symlink_metadata()?.is_file());
            fs::remove_file(p)?
        }
    }
    use std::io::Write;
    fs::File::create_new(f)?.write_all(&bytes)?;
    fs::File::create_new(digest)?.write_all(format!("{:x}", Sha256::digest(&bytes)).as_bytes())?;
    Ok((bytes, false))
}
fn cached_png(
    im: &Img,
    run: &Path,
    k: &str,
    f: impl FnOnce() -> Result<Vec<P>>,
) -> Result<(Vec<P>, bool)> {
    let (data, hit) = cache(run, k, "png", || {
        let mut buf = std::io::Cursor::new(Vec::new());
        picture(im, &f()?).write_to(&mut buf, image::ImageFormat::Png)?;
        Ok(buf.into_inner())
    })?;
    let p = image::load_from_memory(&data)?.into_rgba8();
    ensure!(p.dimensions() == (im.w as u32, im.h as u32));
    Ok((p.pixels().map(|p| p.0).collect(), hit))
}
fn cached_mask(im: &Img, run: &Path, k: &str, f: impl FnOnce() -> Result<M>) -> Result<(M, bool)> {
    let (bits, hit) = cache(run, k, "bits", || {
        let m = f()?;
        Ok(m.chunks(8)
            .map(|p| {
                p.iter()
                    .enumerate()
                    .fold(0, |a, (i, &b)| a | ((b as u8) << i))
            })
            .collect())
    })?;
    let n = im.p.len();
    ensure!(bits.len() == n.div_ceil(8));
    Ok((
        (0..n).map(|i| bits[i / 8] & (1 << (i % 8)) != 0).collect(),
        hit,
    ))
}
pub fn get_mask(im: &Img, run: &Path, k: &str) -> Result<M> {
    Ok(cached_mask(im, run, k, || bail!("mask damaged, recompute"))?.0)
}
pub fn render(im: &Img, plan: &V, run: &Path, dir: &Path, raw: &RgbaImage) -> Result<V> {
    let n = im.p.len();
    let w = im.w;
    let mut overlay = raw.clone();
    let source_hash = plan["source_sha256"].as_str().unwrap();
    let mut selected: HashMap<String, M> = HashMap::new();
    let mut deps = json!({});
    let mut sam = None;
    let mut locked = vec![false; n];
    let bp = &plan["background"]["known_points"];
    let base = &plan["base"];
    let common = json!([
        source_hash,
        plan["background"],
        env!("CARGO_PKG_VERSION"),
        hash(&std::env::current_exe()?)?
    ]);
    let bk = key(json!([common, base]));
    let (mut out, base_hit) = cached_png(im, run, &bk, || im.base(base))?;
    let mut report = json!({"base":{"patch":bk,"reused":base_hit}});
    let mut regs: Vec<_> = arr(&plan["regions"])?.iter().collect();
    regs.sort_by_key(|r| r["priority"].as_i64().unwrap_or(20));
    for r in regs {
        let s = &r["selector"];
        let id = r["id"].as_str().unwrap();
        let mut inputs = vec![];
        if let Some(a) = r["around"].as_str() {
            inputs.push(deps[a].clone())
        }
        if let Some(a) = s["inputs"].as_array() {
            for i in a {
                inputs.push(deps[i.as_str().context("mask id")?].clone())
            }
        }
        let mut external = None;
        if s["backend"] == "mask" {
            let path = local(run, s["path"].as_str().context("mask path")?)?;
            inputs.push(json!(hash(&path)?));
            external = Some(path)
        }
        let mk = key(json!(["mask", common, s, r["around"], inputs]));
        deps[id] = json!(mk);
        let (mask, mhit) = cached_mask(im, run, &mk, || {
            let m = if let Some(parent) = r["around"].as_str() {
                selected.get(parent).context("missing parent")?.clone()
            } else {
                match s["backend"].as_str() {
                    Some("op" | "pockets") => ops::select(im, s, &selected, source_hash)?,
                    Some("mask") => {
                        let a = open(&external.unwrap())?;
                        ensure!(
                            a.dimensions() == raw.dimensions()
                                && a.pixels()
                                    .all(|p| p[3] == 255 && p[0] == p[1] && p[1] == p[2]),
                            "aligned opaque grayscale mask required"
                        );
                        a.pixels().map(|p| p[0] > 127).collect()
                    }
                    Some("all") => vec![true; n],
                    Some("box") => {
                        let b = im.rect(&s["box"])?;
                        (0..n).map(|i| inside(i, w, b)).collect()
                    }
                    Some("adjacent") => {
                        let b = im.rect(&s["box"])?;
                        let mut interior: M = (0..n)
                            .map(|i| {
                                im.contrast(i) > num(&plan["background"], "tolerance", 16.) as f32
                                    && im.p[i][3] > 0
                            })
                            .collect();
                        let mut possible: M = interior.iter().map(|x| !x).collect();
                        holes(&mut interior, w);
                        for point in arr(bp)? {
                            let (x, y) = im.pt(point)?;
                            if possible[y * w + x] {
                                for j in flood(&mut possible, w, y * w + x) {
                                    interior[j] = false
                                }
                            }
                        }
                        let m = morph(
                            &interior.iter().map(|x| !x).collect::<M>(),
                            w,
                            num(s, "radius", 2.) as usize,
                            true,
                        );
                        (0..n).map(|i| m[i] && inside(i, w, b)).collect()
                    }
                    Some("mobilesam") => {
                        let mut union = vec![false; n];
                        let targets = arr(&s["targets"])?;
                        ensure!(!targets.is_empty() && s["expected_instances"] == targets.len());
                        for t in targets {
                            let mut single = s.clone();
                            single["targets"] = json!([t]);
                            single["expected_instances"] = json!(1);
                            let tk = key(json!(["target", common, single]));
                            let one = cached_mask(im, run, &tk, || {
                                if sam.is_none() {
                                    sam = Some(sam::Sam::new(im, run, source_hash)?)
                                }
                                sam.as_mut().unwrap().select(im, &single, bp)
                            })?
                            .0;
                            let mut cnt = 0;
                            let mut shared = 0;
                            for i in 0..n {
                                if one[i] {
                                    cnt += 1;
                                    shared += union[i] as usize;
                                    union[i] = true
                                }
                            }
                            ensure!(
                                cnt > 0 && shared * 100 <= cnt * 85,
                                "duplicate or empty target"
                            );
                        }
                        union
                    }
                    _ => bail!("unsupported selector"),
                }
            };
            ensure!(m.contains(&true), "empty mask {id}");
            Ok(m)
        })?;
        let kind = r["kind"].as_str().unwrap();
        let pk = key(json!(["patch", common, mk, r]));
        let ck = key(json!([pk, "core"]));
        let sk = key(json!([pk, "support"]));
        let mut computed: Option<Layer> = None;
        let mut compute = || -> Result<()> {
            computed = Some(im.patch(r, &mask)?);
            Ok(())
        };
        let core_file = run.join(format!("cache-{ck}.bits"));
        let sup_file = run.join(format!("cache-{sk}.bits"));
        let valid = |f: &Path| {
            f.is_file() && hash(f).ok() == fs::read_to_string(f.with_extension("bits.sha")).ok()
        };
        if !valid(&core_file) || !valid(&sup_file) {
            compute()?;
        }
        let (patch, hit) = cached_png(im, run, &pk, || {
            if computed.is_none() {
                computed = Some(im.patch(r, &mask)?)
            }
            Ok(std::mem::take(&mut computed.as_mut().unwrap().0))
        })?;
        let core = cached_mask(im, run, &ck, || {
            Ok(computed.as_ref().context("missing core")?.1.clone())
        })?
        .0;
        let support = cached_mask(im, run, &sk, || {
            Ok(computed.as_ref().context("missing support")?.2.clone())
        })?
        .0;
        let boundary = morph(&mask, w, 2, false);
        let mut changed = 0usize;
        for i in 0..n {
            if core[i] {
                let col = [
                    [220, 60, 180],
                    [50, 200, 130],
                    [60, 120, 250],
                    [240, 180, 30],
                ][selected.len() % 4];
                let p = &mut overlay[((i % w) as u32, (i / w) as u32)];
                for c in 0..3 {
                    p[c] = q(0.55 * p[c] as f32 + 0.45 * col[c] as f32)
                }
            }
            if mask[i] && !boundary[i] {
                overlay[((i % w) as u32, (i / w) as u32)] = Rgba([255, 40, 110, 255]);
            }
            if kind == "mask" || !support[i] || (kind == "glow" && locked[i]) {
                continue;
            }
            if !matches!(kind, "glow" | "panel" | "opaque_subject")
                || patch[i][3] >= out[i][3]
                || core[i]
            {
                changed += (out[i] != patch[i]) as usize;
                out[i] = patch[i]
            }
            locked[i] |= core[i];
        }
        let count = |m: &M| m.iter().filter(|x| **x).count();
        report[id] = json!({"mask":mk,"patch":pk,"core":ck,"support":sk,"kind":kind,"selected":count(&mask),"protected":count(&core),"area":count(&support),"partial":patch.iter().filter(|p|p[3]>0&&p[3]<255).count(),"changed":changed,"reused":hit&&computed.is_none(),"mask_reused":mhit});
        selected.insert(id.into(), mask);
    }
    let mut errors = vec![];
    if (0..n).any(|i| locked[i] && out[i] != im.p[i]) {
        errors.push("protected core changed")
    }
    for pt in arr(bp)? {
        let (x, y) = im.pt(pt)?;
        if out[y * w + x][3] > 32 {
            errors.push("background remains")
        }
    }
    if !out.iter().any(|p| p[3] > 0) {
        errors.push("empty output")
    }
    let candidate = picture(im, &out);
    save_new(&candidate, &dir.join("candidate.png"))?;
    sheet(&candidate, raw, &overlay, dir)?;
    let rect = edge_box(&candidate, &plan["detail_crop"])?;
    detail(raw, &candidate, None, rect, &dir.join("edge.png"))?;
    Ok(json!({"layers":report,"errors":errors,"crop":rect}))
}
