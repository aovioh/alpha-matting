use super::*;
type D = [f64; 3];
fn dot3(a: D, b: D) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
struct Window {
    center: usize,
    mean: D,
    inv: [D; 3],
}
fn windows(
    x: &[D],
    w: usize,
    r: usize,
    eps: f64,
    active: &[bool],
) -> Result<(Vec<Window>, Vec<usize>)> {
    let offsets: Vec<_> = (0..=2 * r)
        .flat_map(|i| (0..=2 * r).map(move |j| i * w + j))
        .collect();
    let count = offsets.len() as f64;
    let mut result = Vec::new();
    for y in 0..x.len() / w - 2 * r {
        for j in 0..w - 2 * r {
            let index = y * w + j;
            if !active.is_empty() && !offsets.iter().any(|k| active[index + k]) {
                continue;
            }
            let mut mean = [0.; 3];
            for &k in &offsets {
                for c in 0..3 {
                    mean[c] += x[index + k][c] / count
                }
            }
            let mut g = [[0.; 3]; 3];
            for &k in &offsets {
                let v: D = std::array::from_fn(|c| x[index + k][c] - mean[c]);
                for a in 0..3 {
                    for b in a..3 {
                        g[a][b] += v[a] * v[b] / count
                    }
                }
            }
            for a in 0..3 {
                g[a][a] += eps
            }
            let [[a, b, c], [_, d, e], [_, _, f]] = g;
            let (aa, ab, ac, bb, bc, cc) = (
                d * f - e * e,
                c * e - b * f,
                b * e - c * d,
                a * f - c * c,
                b * c - a * e,
                a * d - b * b,
            );
            let det = a * aa + b * ab + c * ac;
            ensure!(det > 0., "singular local regression");
            let inv = [[aa, ab, ac], [ab, bb, bc], [ac, bc, cc]].map(|row| row.map(|v| v / det));
            result.push(Window {
                center: index,
                mean,
                inv,
            });
        }
    }
    Ok((result, offsets))
}
impl Window {
    fn fit(&self, x: &[D], alpha: &[f64], offsets: &[usize]) -> (D, f64) {
        let mut avg = 0.;
        let mut cross = [0.; 3];
        for &k in offsets {
            let i = self.center + k;
            avg += alpha[i];
            for c in 0..3 {
                cross[c] += x[i][c] * alpha[i]
            }
        }
        avg /= offsets.len() as f64;
        for c in 0..3 {
            cross[c] = cross[c] / offsets.len() as f64 - self.mean[c] * avg
        }
        let slopes = self.inv.map(|row| dot3(row, cross));
        (slopes, avg - dot3(slopes, self.mean))
    }
}
fn solve(
    x: &[D],
    w: usize,
    fg: &M,
    bg: &M,
    start: &[f32],
    max: usize,
    tol: f64,
) -> Result<Vec<f64>> {
    let start_time = std::time::Instant::now();
    let n = x.len();
    let active: M = (0..n).map(|i| !fg[i] && !bg[i]).collect();
    let ids: Vec<_> = (0..n).filter(|&i| active[i]).collect();
    let (windows, offs) = windows(x, w, 1, 1e-7, &active)?;
    let mut alpha: Vec<_> = fg.iter().map(|&b| b as u8 as f64).collect();
    if ids.is_empty() {
        return Ok(alpha);
    }

    let parallel = rayon::current_num_threads() > 1 && windows.len() > 4000;
    let chunk = w * 16;
    let mut tmp = vec![0.; n];
    // Overlap input windows across stripes. Only the owning stripe writes each row.
    let apply = |a: &[f64], z: &mut [f64]| {
        let calc = |part: usize, block: &mut [f64]| {
            let lo = part * chunk;
            let hi = lo + block.len();
            block.fill(0.);
            let first = windows.partition_point(|win| win.center + 2 * w + 2 < lo);
            let last = windows.partition_point(|win| win.center < hi);
            for win in &windows[first..last] {
                let (s, b) = win.fit(x, a, &offs);
                for &k in &offs {
                    let i = win.center + k;
                    if i >= lo && i < hi {
                        block[i - lo] += a[i] - (b + dot3(s, x[i]));
                    }
                }
            }
        };
        if parallel {
            use rayon::prelude::*;
            z.par_chunks_mut(chunk)
                .enumerate()
                .for_each(|(i, b)| calc(i, b));
        } else {
            calc(0, z)
        }
        for &i in &ids {
            z[i] += 2e-4 * a[i]
        }
    };
    let mut rhs = vec![0.; n];
    apply(&alpha, &mut rhs);
    let mut v = vec![0.; n];
    for &i in &ids {
        v[i] = start[i] as f64;
        rhs[i] = 2e-4 * v[i] - rhs[i]
    }
    let dot = |a: &[f64], b: &[f64]| ids.iter().map(|&i| a[i] * b[i]).sum::<f64>();
    let mut residual = vec![0.; n];
    apply(&v, &mut residual);
    for &i in &ids {
        residual[i] = rhs[i] - residual[i]
    }
    let mut p = vec![0.; n];
    for &i in &ids {
        p[i] = residual[i]
    }

    let mut rr = dot(&residual, &residual);
    let limit = (tol * tol * dot(&rhs, &rhs)).max(1e-14);
    let mut it = 0;
    while rr > limit && it < max {
        apply(&p, &mut tmp);
        let ap = &tmp;
        let den = dot(&p, &ap);
        ensure!(den > 0. && den.is_finite(), "unstable fur solver");
        let step = rr / den;
        for &i in &ids {
            v[i] += step * p[i];
            residual[i] -= step * ap[i]
        }
        let next = dot(&residual, &residual);
        for &i in &ids {
            p[i] = residual[i] + (next / rr) * p[i]
        }

        rr = next;
        it += 1;
    }
    apply(&v, &mut tmp);
    rr = ids.iter().map(|&i| (rhs[i] - tmp[i]).powi(2)).sum();
    eprintln!("solve_ms {}", start_time.elapsed().as_millis());
    eprintln!(
        "fur width={w} iterations={it} relative residual={} converged={}",
        (rr / dot(&rhs, &rhs).max(1e-16)).sqrt(),
        rr <= limit
    );
    ensure!(
        rr.is_finite() && rr <= limit,
        "fur did not converge, revise settings"
    );
    for &i in &ids {
        alpha[i] = v[i].clamp(0., 1.)
    }
    Ok(alpha)
}
fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn matte(
    im: &Img,
    mask: &M,
    out: &mut [P],
    locked: &mut M,
    support: &mut M,
    s: &V,
) -> Result<()> {
    let (w, h) = (im.w, im.h);
    let n = w * h;
    let short = w.min(h) as f64;
    ensure!(short >= 5.);
    let inner = num(s, "inner_width", (short * 0.035).round_ties_even().max(24.)) as f32;
    let outer = num(s, "outer_width", (short * 0.07).round_ties_even().max(32.)) as f32;
    let side = num(s, "solve_long_side", 960.) as usize;
    let max = num(s, "max_iterations", 500.) as usize;
    let tol = num(s, "solver_tolerance", 2e-5);
    ensure!(
        (256..=1536).contains(&side)
            && (10..=500).contains(&max)
            && (1e-7..=0.01).contains(&tol)
            && (4.0..=512.).contains(&inner)
            && (4.0..=512.).contains(&outer)
    );
    let bg = im.bg.map(|x| x / 255.);
    let source: Vec<C> =
        im.p.iter()
            .map(|p| {
                let a = p[3] as f32 / 255.;
                vec3(|k| (p[k] as f32 / 255.) * a + bg[k] * (1. - a) - bg[k])
            })
            .collect();
    let contrast = |p: C| p.map(f32::abs).into_iter().fold(0., f32::max) * 255.;
    let mut dist = vec![0.; n];
    for value in [true, false] {
        let near = nearest(mask, w, value)?;
        for i in 0..n {
            if value != mask[i] {
                let j = near[i];
                let d = ((i / w).abs_diff(j / w).pow(2) + (i % w).abs_diff(j % w).pow(2)) as f64;
                dist[i] = d.sqrt() as f32 * if value { -1. } else { 1. }
            }
        }
    }
    let mut samples: Vec<_> = (0..n)
        .filter(|&i| dist[i] < -outer)
        .map(|i| contrast(source[i]))
        .filter(|&d| d <= 8.)
        .collect();
    ensure!(
        !samples.is_empty() || s["background_noise"].is_number(),
        "missing background samples"
    );
    samples.sort_unstable_by(f32::total_cmp);
    let rank = samples.len().saturating_sub(1) as f64 * 0.995;
    let t = rank.fract();
    let measured = if samples.is_empty() {
        1.
    } else {
        samples[rank as usize] as f64 * (1. - t) + samples[rank.ceil() as usize] as f64 * t
    };
    let noise = num(s, "background_noise", (measured + 0.5).max(1.5)) as f32;
    ensure!((0.1..=16.).contains(&noise));
    let fg: M = (0..n).map(|i| dist[i] >= inner && im.p[i][3] > 0).collect();
    ensure!(fg.contains(&true), "empty fur core");
    let back = |i: usize| {
        dist[i] < -outer || (!mask[i] && contrast(source[i]) <= noise) || im.p[i][3] == 0
    };
    let mut prior: Vec<_> = (0..n)
        .map(|i| {
            if back(i) {
                0.
            } else if fg[i] {
                1.
            } else {
                smooth((dist[i] + outer) / (inner + outer))
            }
        })
        .collect();
    let mut pw = w;
    let target = side.min(w.max(h));
    let mut levels = vec![target.min(320), target];
    levels.dedup();
    let mut alpha = vec![];
    for level in levels {
        let scale = level as f64 / w.max(h) as f64;
        let (u, v) = (
            (w as f64 * scale).round_ties_even().max(5.) as usize,
            (h as f64 * scale).round_ties_even().max(5.) as usize,
        );
        let down = |x: Vec<f32>| resize(&x, w, u, v, false);
        let mut x = vec![[0.; 3]; u * v];
        for c in 0..3 {
            for (i, y) in down(source.iter().map(|p| p[c]).collect())
                .into_iter()
                .enumerate()
            {
                x[i][c] = y as f64
            }
        }
        let seed = |f: &dyn Fn(usize) -> bool| down((0..n).map(|i| f(i) as u8 as f32).collect());
        let a = seed(&|i| fg[i]);
        let b = seed(&|i| dist[i] < -outer);
        let m = seed(&|i| mask[i]);
        let small_fg = a.into_iter().map(|z| z > 0.999).collect();
        let small_bg = (0..u * v)
            .map(|i| b[i] > 0.999 || (m[i] < 0.001 && contrast(x[i].map(|z| z as f32)) <= noise))
            .collect();
        let z = solve(
            &x,
            u,
            &small_fg,
            &small_bg,
            &resize(&prior, pw, u, v, false),
            max,
            tol,
        )?;
        prior = z.iter().map(|&f| f as f32).collect();
        pw = u;
        if level == target {
            let (wins, off) = windows(&x, u, 2, 1e-5, &[])?;
            let mut co = vec![[0.; 5]; u * v];
            for win in wins {
                let (a, b) = win.fit(&x, &z, &off);
                for &k in &off {
                    let row = &mut co[win.center + k];
                    for c in 0..3 {
                        row[c] += a[c]
                    }
                    row[3] += b;
                    row[4] += 1.
                }
            }
            let up = |c: usize| {
                resize(
                    &co.iter().map(|r| (r[c] / r[4]) as f32).collect::<Vec<_>>(),
                    u,
                    w,
                    h,
                    false,
                )
            };
            alpha = up(3);
            for c in 0..3 {
                for (i, v) in up(c).into_iter().enumerate() {
                    alpha[i] += v * source[i][c]
                }
            }
        }
    }
    for i in 0..n {
        support[i] = dist[i] >= -outer;
        if dist[i] < -outer {
            continue;
        }
        let p = im.p[i];
        if fg[i] {
            out[i] = p;
            locked[i] = true;
            continue;
        }
        let mut a = alpha[i]
            .clamp(0., 1.)
            .max(smooth((dist[i] - inner * 0.65) / (inner * 0.35)));
        for c in 0..3 {
            let d = source[i][c];
            a = a.max(d / (1. - bg[c]).max(1e-6)).max(-d / bg[c].max(1e-6))
        }
        let z = if back(i) { 0 } else { q(a * 255.).min(p[3]) };
        let cov = z as f32 / 255.;
        out[i] = if z == 0 {
            [0; 4]
        } else {
            pixel(
                vec3(|k| ((source[i][k] + bg[k]) - (1. - cov) * bg[k]) / cov * 255.),
                cov,
                z,
            )
        }
    }
    Ok(())
}
