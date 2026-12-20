use super::*;
fn save_page(root: &Path, page: &RgbaImage, kind: &str) -> Result<V> {
    let f = root.join(format!("{kind}-{}.png", stamp()));
    save_new(page, &f)?;
    Ok(json!({"path":f,"hash":hash(&f)?}))
}
fn validate_pages(root: &Path, list: &V) -> Result<()> {
    for page in arr(list)? {
        let f = Path::new(page["path"].as_str().context("page")?);
        ensure!(
            f.parent() == Some(root) && hash(f)? == page["hash"],
            "stale page"
        )
    }
    Ok(())
}
fn path(v: &V) -> Result<&Path> {
    Ok(Path::new(v["run"].as_str().context("job path")?))
}
fn place(page: &mut RgbaImage, img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) {
    let s = (w as f64 / img.width() as f64)
        .min(h as f64 / img.height() as f64)
        .min(1.);
    let a = {
        image::imageops::resize(
            img,
            ((img.width() as f64 * s) as u32).max(1),
            ((img.height() as f64 * s) as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    };
    image::imageops::replace(
        page,
        &a,
        (x + (w - a.width()) / 2) as i64,
        (y + (h - a.height()) / 2) as i64,
    )
}
pub fn dispatch(a: &[String]) -> Result<V> {
    if a[0] == "batch-sheet" {
        ensure!((2..=1000).contains(&a.len()));
        let mut names = std::collections::HashSet::new();
        for f in &a[1..] {
            let src = Path::new(f).canonicalize()?;
            check_path(&std::path::absolute(f)?)?;
            let out = dest(&src);
            ensure!(
                !out.try_exists()? && names.insert(out.to_string_lossy().to_lowercase()),
                "collision"
            );
        }
        let mut jobs = json!({});
        let mut pages = vec![];
        let mut root = PathBuf::new();
        for (p, chunk) in a[1..].chunks(6).enumerate() {
            let mut board = RgbaImage::from_pixel(1200, 900, Rgba([47, 47, 47, 255]));
            for (i, f) in chunk.iter().enumerate() {
                let id = p * 6 + i + 1;
                let r = start(Path::new(f), false)?;
                if id == 1 {
                    root = path(&r)?.to_owned()
                }
                let x = (i % 3) as u32 * 400;
                let y = (i / 3) as u32 * 450;
                place(&mut board, &open(Path::new(f))?, x, y + 26, 400, 420);
                ops::number(&mut board, x + 6, y + 4, id);
                jobs[id.to_string()] = json!({"run":r["run"],"source":r["source"]});
            }
            pages.push(save_page(&root, &board, "originals")?)
        }
        let f = root.join(format!("members-{}.json", stamp()));
        let data = json!({"jobs":jobs,"pages":pages,"manifest":f});
        write_json(&f, data.clone())?;
        return Ok(data);
    }
    let f = Path::new(&a[1]).canonicalize()?;
    let root = f.parent().context("group")?;
    let data = load(&f)?;
    ensure!(data["manifest"] == json!(f), "moved manifest");
    ensure!(arr(&data["pages"])?.len() > 0, "empty group");

    validate_pages(root, &data["pages"])?;
    if matches!(a[0].as_str(), "batch-flat" | "batch-sam") {
        ensure!(a.len() == 4 && a[3] == "--source-viewed");
        let flat = a[0] == "batch-flat";
        let pick = load(Path::new(&a[2]))?;
        let items = pick["items"].as_object().context("items")?;
        let workers = num(&pick, "workers", 2.) as usize;
        ensure!((1..=8).contains(&workers) && !items.is_empty());
        let mut rows = vec![];
        for (id, rec) in items {
            let run = path(&data["jobs"][id])?.to_owned();
            let j = Job::get(&run)?;
            j.verify()?;
            ensure!(j.state["revision"] == 0);
            let recipe = if rec.is_string() {
                json!({"profile":"flat","reason":rec})
            } else {
                rec.clone()
            };
            ensure!(
                (recipe["profile"] == "flat") == flat,
                "use the appropriate batch group"
            );
            if flat {
                ensure!(
                    recipe["regions"].is_null() || recipe["regions"] == json!([]),
                    "defer regional work"
                )
            }
            rows.push((id.clone(), run, recipe));
        }
        let stats = advisor::live(rows.len(), workers, 0)?;
        let workers = workers.min(stats["hardware"].as_u64().unwrap() as usize);
        ensure!(workers > 0, "resource pressure: retry batch later");
        let _b = budget::Budget::acquire(8)?;
        let mut results = vec![];
        let render = |(id, run, rec): &(String, PathBuf, V)| -> Result<V> {
            let mut j = Job::get(run)?;
            let mut result = j.process(rec.clone())?;
            result["id"] = json!(id);
            result["digest"] = j.state["files"]["candidate.png"].clone();
            Ok(result)
        };
        for group in rows.chunks(if flat {
            workers.min(rayon::current_num_threads())
        } else {
            1
        }) {
            use rayon::prelude::*;
            let r = if flat {
                group.par_iter().map(render).collect::<Vec<_>>()
            } else {
                group.iter().map(render).collect()
            };
            for ((id, run, _), v) in group.iter().zip(r) {
                results.push(v.unwrap_or_else(|e| json!({"id":id,"run":run,"error":e.to_string()})))
            }
        }
        if !flat {
            return Ok(json!({"jobs":results}));
        }
        let mut pages = vec![];
        let mut jobs = json!({});
        let ready: Vec<_> = results
            .iter()
            .filter(|v| v.get("error").is_none())
            .collect();
        for chunk in ready.chunks(4) {
            let mut board = RgbaImage::from_pixel(1680, 1380, Rgba([46, 46, 46, 255]));
            for (i, v) in chunk.iter().enumerate() {
                let id = v["id"].as_str().unwrap();
                let d = Path::new(v["evidence"].as_str().unwrap());
                let x = (i % 2) as u32 * 840;
                let y = (i / 2) as u32 * 690;
                ops::number(&mut board, x + 6, y + 4, id.parse()?);
                place(
                    &mut board,
                    &open(&d.join("review.png"))?,
                    x,
                    y + 24,
                    840,
                    460,
                );
                place(
                    &mut board,
                    &open(&d.join("edge.png"))?,
                    x,
                    y + 490,
                    840,
                    190,
                );
                jobs[id] = (*v).clone();
            }
            pages.push(save_page(root, &board, "samples")?)
        }
        let m = root.join(format!("group-{}.json", stamp()));
        let response = json!({"manifest":m,"pages":pages,"jobs":jobs,"results":results});
        write_json(&m, response.clone())?;
        return Ok(response);
    }
    ensure!(a[0] == "batch-decide" && a.len() == 3);
    let reviews = load(Path::new(&a[2]))?;
    let items = reviews["items"].as_object().context("review items")?;
    ensure!(
        !items.is_empty() && items.len() == data["jobs"].as_object().context("jobs")?.len(),
        "review every displayed ID"
    );
    let mut tasks = vec![];
    for (id, v) in items {
        let record = &data["jobs"][id];
        let j = Job::get(path(record)?)?;
        j.verify()?;
        ensure!(
            record["digest"] == j.state["files"]["candidate.png"]
                && record["revision"] == j.state["revision"]
                && v["revision"] == record["revision"]
                && text(&v["notes"]),
            "stale or incomplete item"
        );
        ensure!(
            matches!(
                j.state["status"].as_str(),
                Some("review_required" | "qa_failed")
            ),
            "item already reviewed"
        );
        let mut rev = v.clone();
        rev["viewed"] = reviews["viewed"].clone();
        if rev["decision"] != "defer" {
            j.validate_review(&rev)?;
        }
        tasks.push((j, rev))
    }
    let mut result = vec![];
    for (mut j, v) in tasks {
        if v["decision"] == "defer" {
            result.push(j.summary())
        } else {
            result.push(j.decision(v)?)
        }
    }
    Ok(json!(result))
}
