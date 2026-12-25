//! Bounded multi-row atlas, avoiding texture-size overflow with a full custom button set.
pub fn atlas_layout(sizes: &[(u32,u32)], limit:u32) -> Option<(u32,u32,Vec<(u32,u32)>)> {
    let mut positions=Vec::with_capacity(sizes.len());
    let(mut x,mut y,mut row_height,mut width)=(0u32,0u32,0u32,0u32);
    for &(w,h) in sizes {
        if w==0 || h==0 || w>limit || h>limit {return None}
        if x.checked_add(w)?>limit {y=y.checked_add(row_height)?.checked_add(1)?;x=0;row_height=0;}
        if y.checked_add(h)?>limit {return None}
        positions.push((x,y));width=width.max(x+w);x=x.checked_add(w)?.checked_add(1)?;row_height=row_height.max(h);
    }
    Some((width.max(1),(y+row_height).max(1),positions))
}

#[cfg(test)]
mod tests {
    use super::atlas_layout;
    use std::path::Path;

    fn sizes_in(dir: &Path) -> Vec<(u32, u32)> {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok())
                    .filter(|e| e.path().extension().map_or(false, |x| x == "png"))
                    .filter_map(|e| image::image_dimensions(e.path()).ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every sprite the launcher ships has to fit in the overlay's one atlas, or the engine gives up
    /// on all the artwork and falls back to plain drawn shapes (which is how the Transparent design
    /// once lost every sprite: 512 px images pushed the atlas past 2048).
    #[test]
    fn the_shipped_sprites_fit_in_one_atlas() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../androidApp/src/main/assets");
        for dir in [assets.clone(), assets.join("transparent")] {
            let sizes = sizes_in(&dir);
            if sizes.is_empty() {
                continue
            }
            let (_, height, _) = atlas_layout(&sizes, 2048).expect("the sprites do not fit in a 2048 atlas");
            assert!(height <= 1700, "{}: the atlas is {} px tall, too close to the limit", dir.display(), height);
        }
        // The Transparent skin lays over the classic files by name, so what the engine really loads is
        // the transparent set plus the classic files it does not replace.
        let transparent = assets.join("transparent");
        let mut all = sizes_in(&transparent);
        let replaced: Vec<_> = std::fs::read_dir(&transparent)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name())
            .collect();
        for entry in std::fs::read_dir(&assets).unwrap().filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().map_or(false, |x| x == "png") && !replaced.contains(&entry.file_name()) {
                if let Ok(size) = image::image_dimensions(&path) {
                    all.push(size);
                }
            }
        }
        let (_, height, _) = atlas_layout(&all, 2048).expect("the classic and transparent sprites together do not fit");
        assert!(height <= 1700, "the combined atlas is {} px tall, too close to the limit", height);
    }
}
