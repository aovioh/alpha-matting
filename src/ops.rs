use super::*;
use serde_json::json;
fn combine(s: &V, map: &HashMap<String, M>, w: usize) -> Result<M> {
    let op = s["op"].as_str().context("missing op")?;
    let inputs = arr(&s["inputs"])?;
    let get = |v: &V| {
        map.get(v.as_str().context("expected mask id")?)
            .context("unknown or forward mask reference")
    };
    let first = get(inputs.first().context("missing mask")?)?;
    if matches!(op, "dilate" | "erode") {
        let r = s["radius"].as_u64().context("integer radius required")?;
        ensure!(inputs.len() == 1 && (1..=512).contains(&r));
        return Ok(morph(first, w, r as usize, op == "dilate"));
    }
    ensure!(
        inputs.len() >= 2 && matches!(op, "union" | "intersect" | "subtract"),
        "bad operation or arity"
    );
    let mut out = first.clone();
    for v in &inputs[1..] {
        for (p, &b) in out.iter_mut().zip(get(v)?) {
            *p = match op {
                "union" => *p || b,
                "intersect" => *p && b,
                _ => *p && !b,
            }
        }
    }
    Ok(out)
}
struct Pocket {
    pixels: Vec<usize>,
    rect: [usize; 4],
}
fn find(im: &Img, tol: u8) -> Vec<Pocket> {
    let (w, h) = (im.w, im.h);
    let mut free: M = (0..w * h)
        .map(|i| im.p[i][3] == 0 || im.contrast(i) <= tol as f32)
        .collect();
    let mut list = vec![];
    for i in 0..w * h {
        if !free[i] {
            continue;
        }
        let q = flood(&mut free, w, i);
        if q.len() < 4 {
            continue;
        }
        let (mut x, mut y, mut r, mut b) = (w, h, 0, 0);
        for &j in &q {
            x = x.min(j % w);
            y = y.min(j / w);
            r = r.max(j % w + 1);
            b = b.max(j / w + 1)
        }
        if x > 0 && y > 0 && r < w && b < h && q.iter().any(|&j| im.p[j][3] > 0) {
            list.push(Pocket {
                pixels: q,
                rect: [x, y, r, b],
            })
        }
    }
    list.sort_by_key(|p| std::cmp::Reverse(p.pixels.len()));
    list
}
fn token(hash: &str, im: &Img, t: u8) -> String {
    format!("{:x}", Sha256::digest(format!("v1:{hash}:{:?}:{t}", im.bg)))
}
fn tolerance(s: &V) -> Result<u8> {
    if s["tolerance"].is_null() {
        return Ok(16);
    }
    let t: u8 = serde_json::from_value(s["tolerance"].clone())?;
    ensure!(t <= 96);
    Ok(t)
}
pub fn select(im: &Img, s: &V, map: &HashMap<String, M>, hash: &str) -> Result<M> {
    if s["backend"] == "op" {
        return combine(s, map, im.w);
    }
    let t = tolerance(s)?;
    ensure!(s["token"] == token(hash, im, t), "stale pocket IDs");
    let mut mask = vec![false; im.p.len()];
    let ps = find(im, t);
    for v in arr(&s["ids"])? {
        let id = v.as_u64().context("integer id")?;
        ensure!(id > 0);
        for &i in &ps.get(id as usize - 1).context("unknown pocket")?.pixels {
            mask[i] = true
        }
    }
    Ok(mask)
}
pub fn number(img: &mut RgbaImage, x: u32, y: u32, id: usize) {
    let glyphs = [
        0x7b6f, 0x2492, 0x73e7, 0x73cf, 0x5bc9, 0x79cf, 0x79ef, 0x7249, 0x7bef, 0x7bcf,
    ];
    for (pos, c) in id.to_string().bytes().enumerate() {
        let g = glyphs[(c - b'0') as usize];
        for i in 0..15 {
            if g & (1 << (14 - i)) != 0 {
                for dy in 0..3 {
                    for dx in 0..3 {
                        img[(x + pos as u32 * 13 + i % 3 * 3 + dx, y + i / 3 * 3 + dy)] =
                            Rgba([255, 255, 255, 255]);
                    }
                }
            }
        }
    }
}
pub fn board(im: &Img, plan: &V, hash: &str, path: &Path, page: usize) -> Result<V> {
    let t = tolerance(&plan["background"])?;
    let all = find(im, t);
    let filter = &plan["pocket_filter"];
    let [l, u, r, d] = im.rect(&filter["box"])?;
    let list: Vec<_> = all
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            let [a, b, c, e] = p.rect;
            let area = p.pixels.len() as f64;
            a >= l
                && b >= u
                && c <= r
                && e <= d
                && area >= num(filter, "min_area", 4.)
                && area <= num(filter, "max_area", im.p.len() as f64)
        })
        .collect();
    let mut rows = vec![];
    ensure!(
        (1..=list.len().div_ceil(16).max(1)).contains(&page),
        "page out of range"
    );
    let mut sheet = RgbaImage::from_pixel(880, 920, Rgba([30, 35, 43, 255]));
    for (slot, (j, p)) in list
        .iter()
        .copied()
        .skip((page - 1) * 16)
        .take(16)
        .enumerate()
    {
        let [x, y, r, b] = p.rect;
        let pad = 12.max((r - x).max(b - y) / 3);
        let l = x.saturating_sub(pad);
        let top = y.saturating_sub(pad);
        let u = (r + pad).min(im.w) - l;
        let v = (b + pad).min(im.h) - top;
        let mut tile = RgbaImage::from_fn(u as u32, v as u32, |a, b| {
            Rgba(im.p[(top + b as usize) * im.w + l + a as usize])
        });
        for &i in &p.pixels {
            let c = &mut tile[((i % im.w - l) as u32, (i / im.w - top) as u32)];
            *c = Rgba([128 + c[0] / 2, c[1] / 2, 80 + c[2] / 2, 255]);
        }
        let scale = 190. / u.max(v) as f64;
        let thumb = image::imageops::resize(
            &tile,
            ((u as f64 * scale) as u32).max(1),
            ((v as f64 * scale) as u32).max(1),
            image::imageops::FilterType::Triangle,
        );
        let a = (slot % 4 * 220) as u32;
        let b = (slot / 4 * 230) as u32;
        number(&mut sheet, a + 10, b + 5, j + 1);
        image::imageops::replace(
            &mut sheet,
            &thumb,
            (a + (220 - thumb.width()) / 2) as i64,
            (b + 27 + (190 - thumb.height()) / 2) as i64,
        );
        rows.push(json!({"id":j+1,"box":p.rect,"area":p.pixels.len()}))
    }
    if !rows.is_empty() {
        save_new(&sheet, path)?
    }
    return Ok(
        json!({"token":token(hash,im,t),"total":list.len(),"unfiltered":all.len(),"page":page,"items":rows}),
    );
}
