pub fn sheet(im: &RgbaImage, raw: &RgbaImage, overlay: &RgbaImage, dir: &Path) -> Result<()> {
    let (w, h) = im.dimensions();
    let s = (640. / w.max(h) as f64).min(1.);
    let (u, v) = (
        ((w as f64 * s) as u32).max(1),
        ((h as f64 * s) as u32).max(1),
    );
    let mut board = RgbaImage::new(u * 3, v * 2);
    for k in 0..6 {
        let bg = [
            [255, 255, 255],
            [25, 25, 25],
            [45, 121, 126],
            [0, 0, 0],
            [0, 0, 0],
            [0, 0, 0],
        ][k];
        let frame = RgbaImage::from_fn(w, h, |x, y| {
            let p = im[(x, y)];
            let a = p[3] as u32;
            match k {
                3 => Rgba([p[3], p[3], p[3], 255]),
                4 => raw[(x, y)],
                5 => overlay[(x, y)],
                _ => Rgba(std::array::from_fn(|c| {
                    if c == 3 {
                        255
                    } else {
                        ((p[c] as u32 * a + bg[c] * (255 - a) + 127) / 255) as u8
                    }
                })),
            }
        });
        let small = image::imageops::resize(&frame, u, v, image::imageops::FilterType::Triangle);
        image::imageops::replace(
            &mut board,
            &small,
            ((k as u32 % 3) * u).into(),
            ((k as u32 / 3) * v).into(),
        );
    }
    save_new(&board, &dir.join("review.png"))
}
