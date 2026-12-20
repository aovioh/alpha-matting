use super::*;
include!("io.rs");
pub fn stamp() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}
pub fn text(v: &V) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}
pub fn local(run: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != "..",
        "expected a run-local filename"
    );
    let p = run.join(name);
    ensure!(
        p.symlink_metadata()?.is_file() && p.canonicalize()?.parent() == Some(run),
        "unsafe input"
    );
    Ok(p)
}
pub fn dest(src: &Path) -> PathBuf {
    let mut n = src.file_stem().unwrap().to_owned();
    n.push("transparent.png");
    src.with_file_name(n)
}
pub fn check_path(p: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    for x in p.ancestors() {
        if x.as_os_str().is_empty() {
            continue;
        }
        if let Ok(m) = x.symlink_metadata() {
            ensure!(m.file_attributes() & 1024 == 0, "linked path rejected")
        }
    }
    Ok(())
}
pub fn start(path: &Path, candidate: bool) -> Result<V> {
    let absolute = std::path::absolute(path)?;
    check_path(&absolute)?;
    let src = absolute.canonicalize()?;
    let parent = src.parent().context("missing parent")?;
    ensure!(
        src.is_file()
            && parent.parent().is_some()
            && std::env::var_os("USERPROFILE")
                .and_then(|p| fs::canonicalize(p).ok())
                .as_deref()
                != Some(parent),
        "use an image folder"
    );
    ensure!(candidate || !dest(&src).try_exists()?, "output exists");
    let sha = hash(&src)?;
    let raw = open(&src)?;
    let tmp = parent.join(".tmp");
    fs::create_dir_all(&tmp)?;
    checked_dir(&tmp)?;
    let id = format!("alpha-{}", stamp());
    let dir = tmp.join(&id);
    fs::create_dir(&dir)?;
    let brief = analyze(&raw, &dir)?;
    let state = json!({"id":id,"source":src,"hash":sha,"brief":brief,"revision":0,"status":"prepared","candidate_only":candidate,"history":[]});
    write_json(&dir.join("state.json"), state)?;
    Ok(json!({"run":dir,"source":src,"coordinate_view":dir.join("boxes.png"),"brief":brief}))
}
pub struct Job {
    pub run: PathBuf,
    pub src: PathBuf,
    pub state: V,
    _guard: fs::File,
}
impl Job {
    pub fn get(p: &Path) -> Result<Self> {
        check_path(&std::path::absolute(p)?)?;
        let run = p.canonicalize()?;
        checked_dir(&run)?;
        let _ = local(&run, "state.json")?;
        check_path(&run.join(".job-lock"))?;
        let _guard = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .truncate(false)
            .create(true)
            .open(run.join(".job-lock"))?;
        _guard.try_lock().context("job busy")?;
        let state = load(&local(&run, "state.json")?)?;
        let src = PathBuf::from(state["source"].as_str().context("missing source")?);
        let tmp = src.parent().context("source parent")?.join(".tmp");
        checked_dir(&tmp)?;
        let id = state["id"].as_str().context("run ID")?;
        ensure!(
            id.starts_with("alpha-")
                && run.file_name().and_then(|s| s.to_str()) == Some(id)
                && run.parent() == Some(tmp.as_path()),
            "owner mismatch"
        );
        Ok(Self {
            run,
            src,
            state,
            _guard,
        })
    }
    pub fn persist(&self) -> Result<()> {
        let f = self.run.join(format!("pending-{}.json", stamp()));
        write_json(&f, self.state.clone())?;
        fs::rename(f, self.run.join("state.json"))?;
        Ok(())
    }
    pub fn current(&self) -> Result<PathBuf> {
        let name = self.state["folder"].as_str().context("no candidate")?;
        ensure!(
            name.starts_with('v')
                && name
                    .bytes()
                    .all(|c| c.is_ascii_digit() || c == b'v' || c == b'-')
        );
        let d = self.run.join(name);
        checked_dir(&d)?;
        Ok(d)
    }
    pub fn verify(&self) -> Result<()> {
        check_path(&self.src)?;
        ensure!(hash(&self.src)? == self.state["hash"], "source changed");
        if self.state["revision"] != 0 {
            let d = self.current()?;
            for (name, digest) in self.state["files"]
                .as_object()
                .context("missing manifest")?
            {
                ensure!(
                    hash(&local(&d, name)?)? == *digest,
                    "changed evidence: {name}"
                )
            }
        }
        Ok(())
    }
    pub fn summary(&self) -> V {
        json!({"run":self.run,"source":self.src,"revision":self.state["revision"],"status":self.state["status"],"evidence":self.current().ok(),"errors":self.state["errors"],"decision":self.state["decision"],"compare":self.state["compare"],"reuse":self.state["reuse"]})
    }
    pub fn process(&mut self, recipe: V) -> Result<V> {
        self.verify()?;
        ensure!(self.state["revision"] == 0, "use revise");
        let plan = compile(recipe, &self.state, &open(&self.src)?)?;
        self.render(plan)
    }
    fn render(&mut self, plan: V) -> Result<V> {
        let version = self.state["revision"].as_u64().unwrap() + 1;
        ensure!(version <= 3, "revision limit");
        let folder = format!("v{version}-{}", stamp());
        let dir = self.run.join(&folder);
        fs::create_dir(&dir)?;
        let raw = open(&self.src)?;
        let im = make_img(&raw, col(&plan["background"]["rgb"])?);
        let start = std::time::Instant::now();
        write_json(&dir.join("plan.json"), plan.clone())?;
        let mut report = pipeline::render(&im, &plan, &self.run, &dir, &raw)?;
        let alpha = image::GrayImage::from_fn(raw.width(), raw.height(), {
            let img = open(&dir.join("candidate.png"))?;
            move |x, y| image::Luma([img[(x, y)][3]])
        });
        alpha.save(dir.join("alpha.png"))?;
        let mut files = vec![
            "alpha.png",
            "plan.json",
            "report.json",
            "candidate.png",
            "review.png",
            "edge.png",
        ];
        if version > 1 {
            let prev = self.current()?;

            let prior = load(&prev.join("report.json"))?;
            let mut errors = vec![];
            for (id, info) in report["layers"].as_object().unwrap() {
                let old = num(&prior["layers"][id], "protected", 0.);
                let now = num(info, "protected", 0.);
                if old > 0. && (!(0.65..=1.5).contains(&(now / old))) {
                    errors.push(json!({"region":id,"error":"protected area jump","ratio":now/old}));
                }
            }
            report["errors"].as_array_mut().unwrap().extend(errors);
            let last = open(&prev.join("candidate.png"))?;
            self.state["compare"] = compare(&raw, &last, &open(&dir.join("candidate.png"))?, &dir)?;
            files.extend(["delta.png", "comparison.png"]);
            if self.state["pocket_edit"] == true {
                changed_edges(&raw, &last, &open(&dir.join("candidate.png"))?, &dir)?;
                files.push("pocket_edges.png");
            }
        }
        write_json(&dir.join("report.json"), report.clone())?;
        let mut manifest = json!({});
        for f in files {
            manifest[f] = json!(hash(&dir.join(f))?)
        }
        self.state["files"] = manifest;
        self.state["folder"] = json!(folder);
        self.state["revision"] = json!(version);
        self.state["pocket_ids"] = json!([]);
        self.state["decision"] = V::Null;
        self.state["errors"] = report["errors"].clone();
        self.state["reuse"] = json!(report["layers"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, r)| r["reused"] == true)
            .map(|(id, _)| id)
            .collect::<Vec<_>>());
        self.state["status"] = json!(if arr(&report["errors"])?.is_empty() {
            "review_required"
        } else {
            "qa_failed"
        });
        let digest = self.state["files"]["candidate.png"].clone();
        self.state["history"]
            .as_array_mut()
            .unwrap()
            .push(json!({"folder":folder,"digest":digest,"seconds":start.elapsed().as_secs_f64()}));
        self.persist()?;
        Ok(self.summary())
    }
    pub fn validate_review(&self, v: &V) -> Result<String> {
        self.verify()?;
        let d = self.current()?;
        ensure!(
            matches!(
                self.state["status"].as_str(),
                Some("review_required" | "qa_failed")
            ) && v["revision"] == self.state["revision"]
                && text(&v["notes"]),
            "stale/missing review"
        );
        let seen = arr(&v["viewed"])?;
        for f in [
            "light",
            "dark",
            "color",
            "alpha",
            "region_overlay",
            "edge_detail",
        ] {
            ensure!(seen.iter().any(|a| a == f), "missing evidence {f}")
        }
        if self.state["revision"] != 1 {
            ensure!(seen.contains(&json!("comparison")), "compare revisions")
        }
        if self.state["pocket_edit"] == true && v["decision"] == "pass" {
            ensure!(
                seen.contains(&json!("pocket_edges")),
                "review changed edges"
            )
        }
        let status = match v["decision"].as_str() {
            Some("pass") => {
                ensure!(arr(&self.state["errors"])?.is_empty(), "numeric QA failed");
                "approved"
            }
            Some("revise") => {
                let failed = arr(&v["failed_regions"])?;
                let report = load(&d.join("report.json"))?;
                ensure!(
                    self.state["revision"] != 3 && !failed.is_empty(),
                    "two revisions exhausted or no named defect"
                );
                for k in failed {
                    let k = k.as_str().context("failed region")?;
                    ensure!(
                        k == "background" || k == "pockets" || report["layers"].get(k).is_some(),
                        "unknown failed region"
                    )
                }
                "needs_revision"
            }
            Some("blocked") => "blocked",
            _ => bail!("decision must be pass, revise or blocked"),
        };
        Ok(status.into())
    }
    pub fn decision(&mut self, v: V) -> Result<V> {
        let status = self.validate_review(&v)?;
        let record = json!({"review":v,"candidate":self.state["files"]["candidate.png"],"manifest":self.state["files"]});
        self.state["decision"] = record.clone();
        self.state["status"] = json!(status);
        self.state["history"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()["decision"] = record;
        self.persist()?;
        Ok(self.summary())
    }
    pub fn revise(&mut self, edits: V) -> Result<V> {
        self.verify()?;
        ensure!(
            self.state["status"] == "needs_revision" && self.state["revision"] != 3,
            "not open for revision"
        );
        let failed = arr(&self.state["decision"]["review"]["failed_regions"])?;
        let mut p = load(&self.current()?.join("plan.json"))?;
        let original = p.clone();
        let obj = edits.as_object().context("changes object")?;
        ensure!(!obj.is_empty());
        let mut pocket = self.state["pocket_edit"] == true;
        for (k, v) in obj {
            ensure!(
                failed.contains(&json!(k)) && v.is_object(),
                "unnamed change {k}"
            );
            match k.as_str() {
                "base" | "background" => merge(&mut p[k], v),
                "pockets" => {
                    ensure!(
                        v["board_viewed"] == true && text(&v["reason"]),
                        "pocket evidence required"
                    );
                    let observed = arr(&self.state["pocket_ids"])?;
                    ensure!(
                        arr(&v["ids"])?.iter().all(|id| observed.contains(id)),
                        "inspect the numbered page before selecting"
                    );
                    let new = json!({"kind":"cutout","id":format!("holes_{}",self.state["revision"]),"reason":v["reason"],"priority":10000,"radius":num(v,"radius",2.),"selector":{"backend":"pockets","token":v["token"],"ids":v["ids"],"tolerance":p["background"]["tolerance"]}});
                    p["regions"].as_array_mut().unwrap().push(new);
                    pocket = true;
                }
                _ => {
                    let r = p["regions"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .find(|r| r["id"] == *k)
                        .context("region")?;
                    ensure!(
                        v.get("kind").is_none() && v.get("id").is_none(),
                        "keep region identity"
                    );
                    if ["box", "negative", "positive"]
                        .iter()
                        .any(|f| v.get(*f).is_some())
                    {
                        ensure!(
                            r["selector"]["backend"] == "mobilesam"
                                && arr(&r["selector"]["targets"])?.len() == 1
                                && v.as_object()
                                    .unwrap()
                                    .keys()
                                    .all(|k| matches!(k.as_str(), "box" | "negative" | "positive")),
                            "use selector.targets"
                        );
                        merge(&mut r["selector"]["targets"][0], v)
                    } else {
                        merge(r, v)
                    }
                }
            }
        }
        ensure!(p != original, "no change");
        p.as_object_mut().unwrap().remove("source_sha256");
        let plan = compile(p, &self.state, &open(&self.src)?)?;
        self.state["pocket_edit"] = json!(pocket);
        self.render(plan)
    }
    pub fn publish(self, alt: Option<&str>) -> Result<V> {
        self.verify()?;
        ensure!(
            self.state["status"] == "approved"
                && self.state["decision"]["manifest"] == self.state["files"]
                && self.state["errors"] == json!([]),
            "approval missing or stale"
        );
        ensure!(
            self.state["candidate_only"] != true || alt.is_some(),
            "comparison requires alternative output name"
        );
        let mut target = dest(&self.src);
        if let Some(name) = alt {
            ensure!(name.ends_with(".png") && !name.contains(['/', ':', '\\']));
            target = self.src.with_file_name(name)
        }
        ensure!(!target.try_exists()?, "output exists");
        let im = open(&self.current()?.join("candidate.png"))?;
        let cut = tight(&im)?;
        let stage = self.run.join(format!("publish-{}.png", stamp()));
        save_new(&cut, &stage)?;
        ensure!(open(&stage)? == cut);
        let link = fs::hard_link(&stage, &target);
        fs::remove_file(stage)?;
        link?;
        let (mut left, mut top) = im.dimensions();
        for (x, y, p) in im.enumerate_pixels() {
            if p[3] > 0 {
                left = left.min(x);
                top = top.min(y)
            }
        }
        let history = self.state["history"].clone();
        let cleanup = self.cleanup()?;
        Ok(
            json!({"output":target,"original":im.dimensions(),"size":cut.dimensions(),"crop":[left,top,left+cut.width(),top+cut.height()],"history":history,"cleanup":cleanup}),
        )
    }
    pub fn cleanup(self) -> Result<V> {
        let root = self.run.clone();
        let tmp = root.parent().unwrap();
        drop(self);
        for item in fs::read_dir(&root)? {
            let entry = item?;
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            if entry.file_type()?.is_dir()
                && name.starts_with('v')
                && name[1..].split('-').count() == 3
                && name[1..].split('-').all(|s| s.parse::<u128>().is_ok())
            {
                checked_dir(&path)?;
                for f in fs::read_dir(&path)? {
                    let f = f?;
                    let key = f.file_name().to_string_lossy().to_string();
                    if f.file_type()?.is_file()
                        && (matches!(
                            key.as_str(),
                            "review.png"
                                | "candidate.png"
                                | "plan.json"
                                | "report.json"
                                | "edge.png"
                                | "delta.png"
                                | "comparison.png"
                                | "pocket_edges.png"
                                | "alpha.png"
                        ) || generated(&key))
                    {
                        fs::remove_file(f.path())?
                    }
                }
                let _ = fs::remove_dir(path);
            } else if entry.file_type()?.is_file()
                && (matches!(
                    name.as_str(),
                    "boxes.png"
                        | "recipe.json"
                        | "changes.json"
                        | "picks.json"
                        | "batch-review.json"
                        | "sam-picks.json"
                        | "review.json"
                        | "state.json"
                        | ".job-lock"
                ) || generated(&name)
                    || name.strip_prefix("cache-").is_some_and(|s| {
                        s.split_once('.').is_some_and(|(k, ext)| {
                            k.len() == 64
                                && k.bytes().all(|c| c.is_ascii_hexdigit())
                                && matches!(
                                    ext,
                                    "png" | "png.sha" | "bits" | "bits.sha" | "emb" | "emb.sha"
                                )
                        })
                    }))
            {
                fs::remove_file(path)?
            }
        }
        let cleared = fs::remove_dir(&root).is_ok();
        let empty = fs::remove_dir(tmp).is_ok();
        Ok(json!({"run_removed":cleared,"tmp_removed":empty,"path":root}))
    }
}
fn generated(s: &str) -> bool {
    let Some((prefix, rest)) = s.split_once('-') else {
        return false;
    };
    matches!(
        prefix,
        "mask"
            | "trimap"
            | "adjacency"
            | "detail"
            | "holes"
            | "samples"
            | "originals"
            | "decisions"
            | "group"
            | "members"
    ) && rest.rsplit_once('.').is_some_and(|(id, ext)| {
        matches!(ext, "png" | "json")
            && id.split('-').count() == 2
            && id.split('-').all(|s| s.parse::<u128>().is_ok())
    })
}
pub fn command(a: &[String]) -> Result<V> {
    let action = a.first().map(String::as_str).unwrap_or("help");
    if action == "help" {
        return Ok(json!("recommend PENDING HOST_SLOTS | schedule MANIFEST HOST_SLOTS ID ... | start IMAGE | process RUN recipe.json --source-viewed | flat RUN REASON --source-viewed | status RUN | details RUN REGION | detail RUN X Y W H | compare RUN X Y W H | decide RUN review.json | revise RUN changes.json | finish RUN | discard RUN | pockets RUN [page] | batch-sheet | batch-flat | batch-sam | batch-decide"));
    }
    ensure!(a.len() >= 2, "missing input");
    let path = Path::new(&a[1]);
    if action == "recommend" {
        ensure!(a.len() == 3, "recommend PENDING HOST_SLOTS");
        return advisor::live(a[1].parse()?, a[2].parse()?, 0);
    }
    if action == "schedule" {
        return advisor::schedule(a);
    }
    if action.starts_with("batch-") {
        return batch::dispatch(a);
    }
    if action == "start" {
        return start(path, a.get(2).is_some_and(|s| s == "--candidate-only"));
    }
    let mut j = Job::get(path)?;
    if action == "discard" {
        return j.cleanup();
    }
    j.verify()?;
    match action {
        "inspect" => Ok(j.state.clone()),
        "status" => Ok(j.summary()),
        "process" | "flat" => {
            ensure!(
                a.len() == 4 && a[3] == "--source-viewed",
                "review source first"
            );
            let recipe = if action == "flat" {
                json!({"profile":"flat","reason":a[2]})
            } else {
                load(&local(&j.run, &a[2])?)?
            };
            let _budget =
                budget::Budget::acquire(j.state["thread_cap"].as_u64().unwrap_or(8) as usize)?;
            j.process(recipe)
        }
        "decide" | "revise" => {
            ensure!(a.len() == 3);
            let v = load(&local(&j.run, &a[2])?)?;
            if action == "decide" {
                j.decision(v)
            } else {
                let _budget =
                    budget::Budget::acquire(j.state["thread_cap"].as_u64().unwrap_or(8) as usize)?;
                j.revise(v)
            }
        }
        "finish" => {
            ensure!(a.len() <= 3);
            j.publish(a.get(2).map(String::as_str))
        }
        "details" => {
            ensure!(a.len() == 3);
            layer(&j.run, &j.current()?, &a[2])
        }
        "pockets" => {
            let d = j.current()?;
            let plan = load(&d.join("plan.json"))?;
            let im = make_img(&open(&j.src)?, col(&plan["background"]["rgb"])?);
            let file = d.join(format!("holes-{}.png", stamp()));
            let mut v = ops::board(
                &im,
                &plan,
                j.state["hash"].as_str().unwrap(),
                &file,
                a.get(2).map(|p| p.parse()).transpose()?.unwrap_or(1),
            )?;
            if file.exists() {
                v["board"] = json!(file);
                if j.state["pocket_ids"].is_null() {
                    j.state["pocket_ids"] = json!([])
                }
                for item in arr(&v["items"])? {
                    j.state["pocket_ids"]
                        .as_array_mut()
                        .unwrap()
                        .push(item["id"].clone())
                }
                j.persist()?
            }
            Ok(v)
        }
        "detail" | "compare" => {
            ensure!(a.len() == 6);
            let d = j.current()?;
            let im = open(&d.join("candidate.png"))?;
            let rect = edge_box(
                &im,
                &json!(a[2..]
                    .iter()
                    .map(|s| s.parse::<u32>())
                    .collect::<std::result::Result<Vec<_>, _>>()?),
            )?;
            let mut prior = None;
            if action == "compare" {
                let hist = arr(&j.state["history"])?;
                ensure!(hist.len() > 1);
                let prev = &hist[hist.len() - 2];
                let pd = j.run.join(prev["folder"].as_str().unwrap());
                ensure!(pd.parent() == Some(j.run.as_path()));
                checked_dir(&pd)?;
                let f = local(&pd, "candidate.png")?;
                ensure!(hash(&f)? == prev["digest"]);
                prior = Some(open(&f)?)
            }
            let path = d.join(format!("detail-{}.png", stamp()));
            detail(&open(&j.src)?, &im, prior.as_ref(), rect, &path)?;
            Ok(json!(path))
        }
        _ => bail!("unknown command"),
    }
}
