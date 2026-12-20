use super::*;
pub type M = Vec<bool>;
pub fn flood(m: &mut [bool], w: usize, seed: usize) -> Vec<usize> {
    let mut q = vec![seed];
    m[seed] = false;
    let mut k = 0;
    while k < q.len() {
        let i = q[k];
        k += 1;
        for j in [
            i.wrapping_sub(w),
            i + w,
            if i % w > 0 { i - 1 } else { i },
            if i % w + 1 < w { i + 1 } else { i },
        ] {
            if j < m.len() && m[j] {
                m[j] = false;
                q.push(j)
            }
        }
    }
    q
}
pub fn holes(m: &mut M, w: usize) {
    let mut b: M = m.iter().map(|x| !x).collect();
    for i in 0..b.len() {
        if b[i] && (i < w || i + w >= b.len() || i % w == 0 || i % w == w - 1) {
            flood(&mut b, w, i);
        }
    }
    for i in 0..m.len() {
        m[i] |= b[i]
    }
}
pub fn morph(m: &[bool], w: usize, r: usize, dilate: bool) -> M {
    let n = m.len();
    let mut a = vec![n; n];
    for i in 0..n {
        if m[i] == dilate {
            a[i] = 0;
            continue;
        }
        if i >= w {
            a[i] = a[i].min(1 + a[i - w])
        } else if !dilate {
            a[i] = 1
        }
        if i % w > 0 {
            a[i] = a[i].min(1 + a[i - 1])
        } else if !dilate {
            a[i] = 1
        }
    }
    for i in (0..n).rev() {
        if i + w < n {
            a[i] = a[i].min(1 + a[i + w])
        } else if !dilate {
            a[i] = a[i].min(1)
        }
        if i % w + 1 < w {
            a[i] = a[i].min(1 + a[i + 1])
        } else if !dilate {
            a[i] = a[i].min(1)
        }
    }
    a.into_iter().map(|x| (x <= r) == dilate).collect()
}
// Lower envelope of squared distances. Prefer smaller x, then smaller y on ties.
pub fn nearest(m: &[bool], w: usize, value: bool) -> Result<Vec<usize>> {
    ensure!(m.contains(&value), "empty distance seed");
    let n = m.len();
    let h = n / w;
    let mut a = vec![usize::MAX; n];
    for x in 0..w {
        let mut p = usize::MAX;
        for y in 0..h {
            let i = y * w + x;
            if m[i] == value {
                p = i
            }
            a[i] = p
        }
        p = usize::MAX;
        for y in (0..h).rev() {
            let i = y * w + x;
            if m[i] == value {
                p = i
            }
            if p - i < i.abs_diff(a[i]) {
                a[i] = p
            }
        }
    }
    let mut hull: Vec<(usize, i64, i64)> = vec![];
    for y in 0..h {
        hull.clear();
        for x in 0..w {
            let i = a[y * w + x];
            if i == usize::MAX {
                continue;
            }
            let d = (i / w).abs_diff(y) as i64;
            let f = d * d + (x as i64).pow(2);
            let mut z = i64::MIN;
            while let Some(&(j, g, b)) = hull.last() {
                z = (f - g).div_euclid(2 * (x - j % w) as i64) + 1;
                if z > b {
                    break;
                }
                hull.pop();
                z = i64::MIN;
            }
            hull.push((i, f, z));
        }
        let mut k = 0;
        for x in 0..w {
            if k + 1 < hull.len() && hull[k + 1].2 <= x as i64 {
                k += 1
            }
            a[y * w + x] = hull[k].0
        }
    }
    Ok(a)
}
pub fn weights(n: usize, o: usize) -> Vec<Vec<(usize, f64)>> {
    let s = n as f64 / o as f64;
    let r = s.max(1.);
    (0..o)
        .map(|i| {
            let c = (i as f64 + 0.5) * s;
            let mut a = vec![];
            let mut sum = 0.;
            for j in ((c - r + 0.5) as usize)..n.min((c + r + 0.5) as usize) {
                let t = (1. - ((j as f64 + 0.5 - c) / r).abs()).max(0.);
                a.push((j, t));
                sum += t
            }
            for v in &mut a {
                v.1 /= sum
            }
            a
        })
        .collect()
}
pub fn resize(x: &[f32], w: usize, u: usize, v: usize, byte: bool) -> Vec<f32> {
    let h = x.len() / w;
    let mut a = vec![0.; u * h];
    let mut b = vec![0.; u * v];
    for (pass, ww, hh, nn) in [(0, w, h, u), (1, h, u, v)] {
        let ws = weights(ww, nn);
        for j in 0..hh {
            for (i, row) in ws.iter().enumerate() {
                let mut s = 0.;
                for &(k, t) in row {
                    let p = if pass == 0 {
                        x[j * w + k]
                    } else {
                        a[k * u + j]
                    };
                    s += p as f64
                        * if byte {
                            (t * 4194304.).round() / 4194304.
                        } else {
                            t
                        }
                }
                let z = if byte { s.round() } else { s } as f32;
                if pass == 0 {
                    a[j * u + i] = z
                } else {
                    b[i * u + j] = z
                }
            }
        }
    }
    b
}
