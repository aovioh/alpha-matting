pub(crate) fn hash(p: &Path) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(fs::read(p)?)))
}
pub(crate) fn open(p: &Path) -> Result<RgbaImage> {
    let mut dec = image::ImageReader::open(p)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = dec.orientation()?;
    let icc=dec.icc_profile()?;
    let mut im=image::DynamicImage::from_decoder(dec)?;
    im.apply_orientation(orientation);
    let mut rgba=im.into_rgba8();
    if let Some(data)=icc{
        use moxcms::{ColorProfile,Layout};
        let profile=ColorProfile::new_from_slice(&data).context("invalid ICC profile: verify an sRGB export")?;
        ensure!(profile.color_space==moxcms::DataColorSpace::Rgb,"non-RGB ICC input: supply an sRGB export");
        let transform=profile.create_transform_8bit(Layout::Rgb,&ColorProfile::new_srgb(),Layout::Rgb,Default::default())?;
        let mut buf=vec![0u8;rgba.width()as usize*3];
        let mut dest=buf.clone();
        let stride=rgba.width()as usize*4;for row in rgba.as_mut().chunks_exact_mut(stride){
            for (p,s) in row.chunks_exact(4).zip(buf.chunks_exact_mut(3)){s.copy_from_slice(&p[..3])}
            transform.transform(&buf,&mut dest)?;
            for (p,s) in row.chunks_exact_mut(4).zip(dest.chunks_exact(3)){p[..3].copy_from_slice(s)}
        }
    }
    Ok(rgba)
}
pub(crate) fn load(p: &Path) -> Result<V> {
    Ok(serde_json::from_slice(&fs::read(p)?)?)
}
pub(crate) fn write_json(p: &Path, v: V) -> Result<()> {
    fs::write(p, serde_json::to_vec_pretty(&v)?)?;
    Ok(())
}
pub(crate) fn save_new(im: &RgbaImage, p: &Path) -> Result<()> {
    let f = fs::File::create_new(p)?;
    let mut w = std::io::BufWriter::new(f);
    im.write_to(&mut w, image::ImageFormat::Png)?;
    use std::io::Write;
    w.flush()?;
    Ok(())
}
pub(crate) fn tight(im: &RgbaImage) -> Result<RgbaImage> {
    let (mut x, mut y) = im.dimensions();
    let (mut r, mut b) = (0, 0);
    for (i, j, p) in im.enumerate_pixels() {
        if p[3] > 0 {
            x = x.min(i);
            y = y.min(j);
            r = r.max(i + 1);
            b = b.max(j + 1)
        }
    }
    ensure!(r > x && b > y, "empty alpha");
    Ok(image::imageops::crop_imm(im, x, y, r - x, b - y).to_image())
}
pub(crate) fn checked_dir(p: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    let md = p.symlink_metadata()?;
    ensure!(
        md.is_dir() && md.file_attributes() & 1024 == 0,
        "unsafe directory"
    );
    Ok(())
}
