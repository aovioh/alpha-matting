use super::*;
use ort::{session::Session, value::Tensor};
pub struct Sam {
    emb: Vec<f32>,
    u: usize,
    v: usize,
}
fn lerp(i: usize, n: usize, m: usize) -> (usize, usize, f32) {
    let x = ((n as f32 / m as f32) * (i as f32 + 0.5) - 0.5).max(0.);
    let k = x as usize;
    (k, (k + 1).min(n - 1), x - k as f32)
}
fn up<T>(
    x: &[f32],
    stride: usize,
    w: usize,
    h: usize,
    u: usize,
    v: usize,
    f: impl Fn(f32) -> T,
) -> Vec<T> {
    let cols: Vec<_> = (0..u).map(|i| lerp(i, w, u)).collect();
    let mut a = Vec::with_capacity(u * v);
    for y in 0..v {
        let (j, k, b) = lerp(y, h, v);
        for &(l, r, t) in &cols {
            let row = |z: usize| x[z * stride + l] * (1. - t) + x[z * stride + r] * t;
            a.push(f(row(j) * (1. - b) + row(k) * b))
        }
    }
    a
}
impl Sam {
    pub fn new(im: &Img, run: &Path, digest: &str) -> Result<Self> {
        let clock = std::time::Instant::now();
        let (w, h) = (im.w, im.h);
        let scale = 1024. / w.max(h) as f64;
        let (u, v) = (
            (w as f64 * scale).round() as usize,
            (h as f64 * scale).round() as usize,
        );
        ensure!(u * v > 0);
        let k = format!("{:x}", Sha256::digest(format!("emb-v1-{digest}")));
        let (data, reused) = pipeline::cache(run, &k, "emb", || {
            let mut guard = session(true)?;
            let enc = guard.as_mut().unwrap();
            let mut a = vec![0f32; 3 * 1024 * 1024];
            for c in 0..3 {
                let src: Vec<_> = im.p.iter().map(|p| p[c] as f32).collect();
                for (i, x) in resize(&src, w, u, v, true).into_iter().enumerate() {
                    a[c * 1024 * 1024 + i / u * 1024 + i % u] =
                        (x - [123.675, 116.28, 103.53][c]) / [58.395, 57.12, 57.375][c]
                }
            }
            let emb = enc.run(ort::inputs![Tensor::from_array(([1, 3, 1024, 1024], a))?])?[0]
                .try_extract_tensor::<f32>()?
                .1
                .to_vec();
            Ok(emb.iter().flat_map(|x| x.to_le_bytes()).collect())
        })?;
        ensure!(data.len() == 4 * 256 * 64 * 64);
        let emb = data
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        eprintln!("embedding_reused={reused}");
        eprintln!("sam_ms {}", clock.elapsed().as_millis());
        Ok(Self { emb, u, v })
    }
    pub fn select(&mut self, im: &Img, s: &V, bgp: &V) -> Result<M> {
        let (w, h) = (im.w, im.h);
        let n = w * h;
        let mut union = vec![false; n];
        let targets = arr(&s["targets"])?;
        ensure!(
            !targets.is_empty()
                && targets.len() == num(s, "expected_instances", targets.len() as f64) as usize
        );
        for t in targets {
            let mut xy = vec![];
            let mut labels = vec![];
            let mut tests = vec![];
            for (points, label) in [(&t["positive"], 1.), (&t["negative"], 0.), (bgp, 0.)] {
                if points.is_null() {
                    continue;
                }
                for pt in arr(points)? {
                    let (x, y) = im.pt(pt)?;
                    tests.push((y * w + x, label == 1.));
                    xy.extend([x as f64, y as f64]);
                    labels.push(label as f32)
                }
            }
            let rect = im.rect(&t["box"])?;
            if !t["box"].is_null() {
                xy.extend(rect.map(|x| x as f64));
                labels.extend([2., 3.])
            } else {
                ensure!(labels.contains(&1.));
                xy.extend([0., 0.]);
                labels.push(-1.)
            }
            let xy: Vec<f32> = xy
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    (x * if i % 2 == 0 {
                        self.u as f64 / w as f64
                    } else {
                        self.v as f64 / h as f64
                    }) as f32
                })
                .collect();
            let l = labels.len();
            let mut guard = session(false)?;
            let res = guard.as_mut().unwrap().run(ort::inputs![
                Tensor::from_array(([1, 256, 64, 64], self.emb.clone()))?,
                Tensor::from_array(([1, l, 2], xy))?,
                Tensor::from_array(([1, l], labels))?
            ])?;
            let mut best = None;
            let mut rank = f64::NEG_INFINITY;
            for (raw, &score) in res[0]
                .try_extract_tensor::<f32>()?
                .1
                .chunks_exact(65536)
                .zip(res[1].try_extract_tensor::<f32>()?.1)
            {
                let a = up(raw, 256, 256, 256, 1024, 1024, |x| x);
                let mut m = up(&a, 1024, self.u, self.v, w, h, |x| x > 0.);
                if s["fill_holes"] == true {
                    holes(&mut m, w)
                }
                if tests.iter().any(|&(i, b)| m[i] != b) {
                    continue;
                }
                let mut count = 0;
                let mut extra = 0;
                for i in 0..n {
                    if m[i] {
                        count += 1;
                        if !inside(i, w, rect) {
                            extra += 1
                        }
                    }
                }
                let area = count as f64 / n as f64;
                let outside = extra as f64 / count as f64;
                if area > num(s, "min_fraction", 0.00001)
                    && area < num(s, "max_fraction", 0.93)
                    && outside <= num(s, "max_outside_box_fraction", 0.2)
                    && score as f64 - outside > rank
                {
                    rank = score as f64 - outside;
                    best = Some(m)
                }
            }
            let mut m = best.context("No valid SAM candidate, revise points or box")?;
            if s["refine_outline"] == "contrast_component" {
                let mut domain = morph(&m, w, 3, true);
                for i in 0..n {
                    domain[i] &= inside(i, w, rect)
                        && im.contrast(i) > num(s, "contrast_threshold", 30.) as f32
                }
                let mut top = vec![];
                let mut high = 0;
                for i in 0..n {
                    if domain[i] {
                        let q = flood(&mut domain, w, i);
                        let k = q.iter().filter(|&&j| m[j]).count();
                        if k > high {
                            high = k;
                            top = q
                        }
                    }
                }
                ensure!(high > 0);
                m.fill(false);
                for j in top {
                    m[j] = true
                }
                holes(&mut m, w);
            }
            ensure!(
                tests.iter().all(|&(i, b)| m[i] == b),
                "lost foreground or selected background"
            );
            let mut overlap = 0;
            let mut count = 0;
            for i in 0..n {
                if m[i] {
                    count += 1;
                    overlap += union[i] as usize;
                    union[i] = true
                }
            }
            ensure!(overlap * 100 <= count * 85, "duplicate target")
        }
        Ok(union)
    }
}

// A process handles one batch. Keep weights alive, never image-specific state.
fn session(encoder: bool) -> Result<std::sync::MutexGuard<'static, Option<Session>>> {
    use std::sync::Mutex;
    static ENC: Mutex<Option<Session>> = Mutex::new(None);
    static DEC: Mutex<Option<Session>> = Mutex::new(None);
    let mut guard = if encoder { &ENC } else { &DEC }
        .lock()
        .map_err(|_| anyhow::anyhow!("session failed"))?;
    if guard.is_none() {
        let dir = std::env::current_exe()?.parent().unwrap().to_owned();
        ort::init_from(dir.join("onnxruntime.dll").to_string_lossy()).commit()?;
        let name = if encoder {
            "encoder.onnx"
        } else {
            "decoder.onnx"
        };
        *guard = Some(
            Session::builder()?
                .with_intra_threads(rayon::current_num_threads())?
                .commit_from_file(dir.join(name))?,
        );
        eprintln!("loaded {name}");
    }
    Ok(guard)
}
