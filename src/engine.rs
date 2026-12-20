use super::*;
pub(crate) fn arr(v: &V) -> Result<&Vec<V>> {
    v.as_array().context("expected array")
}
pub(crate) fn num(s: &V, k: &str, d: f64) -> f64 {
    s[k].as_f64().unwrap_or(d)
}
pub(crate) fn col(v: &V) -> Result<C> {
    if let Some(value) = v.as_str() {
        let t = value.strip_prefix('#').unwrap_or(value);
        ensure!(t.len() == 6 && t.is_ascii(), "expected RRGGBB");
        let mut a = [0.; 3];
        for c in 0..3 {
            a[c] = u8::from_str_radix(&t[c * 2..c * 2 + 2], 16)? as f32
        }
        return Ok(a);
    }
    let a = serde_json::from_value::<C>(v.clone())?;
    ensure!(a.iter().all(|v| (0.0..=255.).contains(v)));
    Ok(a)
}
pub(crate) fn inside(i: usize, w: usize, [a, b, c, d]: [usize; 4]) -> bool {
    (a..c).contains(&(i % w)) && (b..d).contains(&(i / w))
}
pub(crate) fn q(x: f32) -> u8 {
    x.round_ties_even() as u8
}
pub(crate) fn vec3(f: impl Fn(usize) -> f32) -> C {
    std::array::from_fn(f)
}
pub(crate) fn dot(x: C, y: C) -> f32 {
    x[0] * y[0] + x[1] * y[1] + x[2] * y[2]
}
pub(crate) fn sub(x: C, y: C) -> C {
    vec3(|k| x[k] - y[k])
}
pub(crate) fn rgb(p: P) -> C {
    vec3(|k| p[k] as f32)
}
pub(crate) fn pixel(c: C, a: f32, old: u8) -> P {
    [q(c[0]), q(c[1]), q(c[2]), q(a * 255.).min(old)]
}
pub(crate) struct Img {
    pub p: Vec<P>,
    pub w: usize,
    pub h: usize,
    pub bg: C,
}
impl Img {
    pub(crate) fn pt(&self, v: &V) -> Result<(usize, usize)> {
        let [x, y]: [f64; 2] = serde_json::from_value(v.clone())?;
        ensure!(x >= 0. && y >= 0. && x.round() < self.w as f64 && y.round() < self.h as f64);
        Ok((x.round() as usize, y.round() as usize))
    }
    pub(crate) fn rect(&self, v: &V) -> Result<[usize; 4]> {
        if v.is_null() {
            return Ok([0, 0, self.w, self.h]);
        }
        let [a, b, c, d]: [usize; 4] = serde_json::from_value(v.clone())?;
        ensure!(a < c && b < d && c <= self.w && d <= self.h);
        Ok([a, b, c, d])
    }
    pub(crate) fn contrast(&self, i: usize) -> f32 {
        sub(rgb(self.p[i]), self.bg)
            .map(f32::abs)
            .into_iter()
            .fold(0., f32::max)
    }
    pub(crate) fn ink(&self, out: &mut [P], s: &V, mask: Option<&M>) -> Result<()> {
        let colors = arr(&s["inks"])?
            .iter()
            .map(col)
            .collect::<Result<Vec<_>>>()?;
        ensure!((1..=3).contains(&colors.len()));
        let vs: Vec<_> = colors.iter().map(|&c| sub(c, self.bg)).collect();
        ensure!(
            vs.iter().all(|&d| dot(d, d) >= 64.),
            "pigment too close to matte"
        );
        let cfg = if s["settings"].is_object() {
            &s["settings"]
        } else {
            s
        };
        let noise = num(cfg, "noise_floor", 0.015) as f32;
        ensure!((0.0..1.).contains(&noise));
        let mut sets = vec![];
        for bits in 1..1 << vs.len() {
            let ids: Vec<_> = (0..vs.len()).filter(|k| bits & (1 << k) != 0).collect();
            let mut g = [[0f64; 6]; 3];
            let n = ids.len();
            for i in 0..n {
                for j in 0..n {
                    g[i][j] = dot(vs[ids[i]], vs[ids[j]]) as f64
                }
                for j in 0..3 {
                    g[i][3 + j] = vs[ids[i]][j] as f64
                }
            }
            for i in 0..n {
                let d = g[i][i];
                ensure!(d > 1e-7, "dependent inks");
                for a in &mut g[i] {
                    *a /= d
                }
                for j in 0..n {
                    if j != i {
                        let a = g[j][i];
                        for k in 0..6 {
                            g[j][k] -= g[i][k] * a
                        }
                    }
                }
            }
            sets.push(
                ids.iter()
                    .enumerate()
                    .map(|(j, &id)| (id, vec3(|k| g[j][3 + k] as f32)))
                    .collect::<Vec<_>>(),
            );
        }
        for (i, &p) in self.p.iter().enumerate() {
            if mask.is_some_and(|m| !m[i]) {
                continue;
            }
            let d = sub(rgb(p), self.bg);
            let mut cost = dot(d, d);
            let mut paint = [0.; 3];
            let mut sum = 0.;
            for set in &sets {
                let mut pred = [0.; 3];
                let mut a = 0.;
                let mut ok = true;
                for &(id, v) in set {
                    let x = dot(d, v);
                    if x < -1e-6 {
                        ok = false;
                        break;
                    }
                    a += x.max(0.);
                    pred = vec3(|k| pred[k] + x * vs[id][k])
                }
                let e = sub(d, pred);
                if ok && dot(e, e) < cost {
                    cost = dot(e, e);
                    sum = a;
                    paint = vec3(|k| pred[k] / a.max(1e-6) + self.bg[k])
                }
            }
            let mut a = ((sum - noise) / (1. - noise)).clamp(0., 1.);
            if a < num(cfg, "alpha_cutoff", 0.01) as f32 {
                a = 0.
            }
            let b = ((a - 0.6) / 0.4).clamp(0., 1.);
            out[i] = if mask.is_none()
                && cfg["preserve_unmodeled"] != false
                && cost > 1200.
                && a >= 0.85
            {
                p
            } else {
                pixel(
                    vec3(|k| {
                        paint[k] * (1. - b) + (self.bg[k] + d[k] / a.max(1e-6)).clamp(0., 255.) * b
                    }),
                    a,
                    p[3],
                )
            };
        }
        Ok(())
    }

    pub fn base(&self, base: &V) -> Result<Vec<P>> {
        let n = self.p.len();
        let w = self.w;
        let mut out = vec![[0; 4]; n];
        match base["method"].as_str().unwrap_or("transparent") {
            "inks" => self.ink(&mut out, base, None)?,
            "transparent" => (),
            "connected" => {
                let mut inv: M = (0..n)
                    .map(|i| {
                        self.contrast(i) > num(base, "background_tolerance", 16.) as f32
                            && self.p[i][3] > 0
                    })
                    .collect();
                holes(&mut inv, w);
                let radius = num(base, "edge_radius", 2.) as usize;
                ensure!(radius <= 64);
                let mut inside = inv.clone();
                for _ in 0..radius {
                    let prev = inside.clone();
                    for i in 0..n {
                        if prev[i] {
                            let x = i % w;
                            let y = i / w;
                            inside[i] = (y.saturating_sub(1)..=(y + 1).min(self.h - 1)).all(|v| {
                                (x.saturating_sub(1)..=(x + 1).min(w - 1)).all(|u| prev[v * w + u])
                            });
                        }
                    }
                }
                for i in 0..n {
                    if inv[i] {
                        let p = self.p[i];
                        out[i] = p;
                        if !inside[i] {
                            let d = sub(rgb(p), self.bg);
                            let a = vec3(|k| {
                                (d[k] / (255. - self.bg[k]).max(1e-6))
                                    .max(-d[k] / self.bg[k].max(1e-6))
                            })
                            .into_iter()
                            .fold(0., f32::max);
                            out[i] = pixel(
                                vec3(|k| (p[k] as f32 - (1. - a) * self.bg[k]) / a.max(1e-6)),
                                a,
                                p[3],
                            );
                        }
                    }
                }
            }
            _ => bail!("unknown base"),
        };
        Ok(out)
    }
    pub fn patch(&self, r: &V, mask: &M) -> Result<(Vec<P>, M, M)> {
        let n = self.p.len();
        let w = self.w;
        let bg = self.bg;
        let mut out = vec![[0; 4]; n];
        let mut support = mask.clone();
        let mut locked = vec![false; n];
        match r["kind"].as_str().unwrap_or("opaque_subject") {
            "ink" => self.ink(&mut out, r, Some(&mask))?,
            "protect" => {
                for i in 0..n {
                    if mask[i] {
                        locked[i] = true;
                        out[i] = self.p[i]
                    }
                }
            }
            "cutout" => {
                let radius = num(r, "radius", 2.) as usize;
                ensure!(radius <= 16);
                let band = morph(&mask, w, radius, true);
                support = band.clone();
                for i in 0..n {
                    if mask[i] {
                        out[i] = [0; 4]
                    } else if band[i] {
                        let c = rgb(self.p[i]);
                        let d = sub(c, bg);
                        let a =
                            vec3(|k| (d[k] / (255. - bg[k]).max(1.)).max(-d[k] / bg[k].max(1.)))
                                .into_iter()
                                .fold(0., f32::max)
                                .clamp(0., 1.);
                        out[i] = pixel(
                            vec3(|k| (c[k] - (1. - a) * bg[k]) / a.max(1e-6)),
                            a,
                            self.p[i][3],
                        );
                    }
                }
            }
            "remove" => {
                for i in 0..n {
                    if mask[i] {
                        out[i] = [0; 4]
                    }
                }
            }
            "fur" => fur::matte(
                self,
                &mask,
                &mut out,
                &mut locked,
                &mut support,
                &r["matting"],
            )?,
            "opaque_subject" | "panel" => {
                let e = &r["edge"];
                let core = morph(&mask, w, num(e, "width", 3.) as usize, false);
                let sup = morph(&mask, w, num(e, "outward", 1.) as usize, true);
                support = sup.clone();
                let near = nearest(&core, w, true)?;
                for i in 0..n {
                    if !sup[i] {
                        continue;
                    }
                    let p = self.p[i];
                    if core[i] {
                        out[i] = p;
                        locked[i] = true;
                        continue;
                    }
                    let c = rgb(self.p[near[i]]);
                    let v = sub(c, bg);
                    let d = sub(rgb(p), bg);
                    let mut a = (dot(d, v) / dot(v, v).max(1.)).clamp(0., 1.);
                    if a < 0.02 {
                        a = 0.
                    }
                    let mix = ((a - 0.25) / 0.5).clamp(0., 1.);
                    let mut patch = pixel(
                        vec3(|k| {
                            c[k] * (1. - mix)
                                + ((p[k] as f32 - (1. - a) * bg[k]) / a.max(0.02)).clamp(0., 255.)
                                    * mix
                        }),
                        a,
                        p[3],
                    );
                    patch[3] = ((a as f64 * 255.).round_ties_even() as u8).min(p[3]);
                    if patch[3] >= out[i][3] {
                        out[i] = patch
                    }
                }
            }
            "glow" => {
                support.fill(false);
                let outer = morph(&mask, w, num(r, "radius", 35.) as usize, true);
                let inner = morph(&mask, w, num(r, "inner_width", 5.) as usize, false);
                let noise = num(r, "noise_floor", 0.01) as f32;
                for i in 0..n {
                    if !outer[i] || inner[i] {
                        continue;
                    }
                    let p = self.p[i];
                    let c = rgb(p);
                    if c.into_iter().fold(0., f32::max) - c.into_iter().fold(255., f32::min)
                        < num(r, "min_chroma", 6.) as f32
                    {
                        continue;
                    }
                    support[i] = true;
                    let d = sub(c, bg);
                    let a = vec3(|k| (d[k] / (255. - bg[k]).max(1.)).max(-d[k] / bg[k].max(1.)))
                        .into_iter()
                        .fold(0., f32::max);
                    let a = ((a - noise) / (1. - noise)).clamp(0., 1.);
                    let patch = pixel(vec3(|k| (c[k] - (1. - a) * bg[k]) / a.max(0.01)), a, p[3]);
                    if patch[3] >= out[i][3] {
                        out[i] = patch
                    }
                }
            }
            "mask" => (),
            _ => bail!("unsupported region"),
        }
        Ok((out, locked, support))
    }
}
