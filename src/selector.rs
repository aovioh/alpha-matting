            let mask = if let Some(parent) = r["around"].as_str() {
                selected.get(parent).context("missing parent")?.clone()
            } else {
                match s["backend"].as_str() {
                    Some("op" | "pockets") => ops::select(self, s, &selected, source_hash)?,
                    Some("all") => vec![true; n],
                    Some("box") => {
                        let b = self.rect(&s["box"])?;
                        (0..n).map(|i| inside(i, w, b)).collect()
                    }
                    Some("mobilesam") => {
                        if sam.is_none() {
                            sam = Some(sam::Sam::new(self)?)
                        }
                        sam.as_mut().unwrap().select(self, s, bp)?
                    }
                    _ => bail!("unsupported selector"),
                }
            };
