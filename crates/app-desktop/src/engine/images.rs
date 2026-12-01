//! Image diff preview: loads the "before" and "after" versions of an image file for a
//! diff and decodes them on the worker thread (the UI only uploads textures).
use super::*;

/// Largest image (either side) decoded for preview; bigger files show only their size.
pub const MAX_PREVIEW_BYTES: usize = 32 * 1024 * 1024;

/// Decoded sides of an image diff.
pub struct ImagePair {
    pub path: String,
    /// The diff these sides belong to.
    pub key: DiffKey,
    pub old: Option<crisol::egui::ColorImage>,
    pub new: Option<crisol::egui::ColorImage>,
    /// Byte sizes of each side (shown even when not decoded).
    pub sizes: [Option<usize>; 2],
    /// Uploaded textures, created lazily by the UI.
    pub textures: Option<[Option<crisol::egui::TextureHandle>; 2]>,
}

impl std::fmt::Debug for ImagePair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagePair")
            .field("path", &self.path)
            .field("sizes", &self.sizes)
            .finish_non_exhaustive()
    }
}

/// File extensions previewed as images.
pub fn is_image(path: &str) -> bool {
    let ext = path
        .rsplit_once('.')
        .map(|x| x.1.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico"
    )
}

/// Where each side of `key` comes from: a `rev:path` spec, or `None` for the working tree.
/// The outer `Option` is `None` when that side does not exist (e.g. untracked files).
pub fn sources(key: &DiffKey, path: &str) -> [Option<Option<String>>; 2] {
    match key {
        DiffKey::Unstaged(_) => [Some(Some(format!(":{path}"))), Some(None)],
        DiffKey::Staged(_) => [Some(Some(format!("HEAD:{path}"))), Some(Some(format!(":{path}")))],
        DiffKey::Untracked(_) => [None, Some(None)],
        DiffKey::Commit(oid) => [
            Some(Some(format!("{oid}^:{path}"))),
            Some(Some(format!("{oid}:{path}"))),
        ],
        DiffKey::Compare(a, b) => [
            Some(Some(format!("{a}:{path}"))),
            Some(b.as_ref().map(|b| format!("{b}:{path}"))),
        ],
    }
}

fn decode(bytes: &[u8]) -> Option<crisol::egui::ColorImage> {
    if bytes.len() > MAX_PREVIEW_BYTES {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(crisol::egui::ColorImage::from_rgba_unmultiplied(
        size,
        img.as_raw(),
    ))
}

impl Engine {
    /// Load both sides of an image diff (P0: the user is looking at it).
    pub fn load_images(&self, id: ProjectId, root: &Path, key: DiffKey, file: String) {
        let Some(repo) = self.repo(root) else { return };
        let root = root.to_path_buf();
        self.submit(
            Some(id),
            Priority::P0,
            Some(format!("images:{id}:{file}")),
            format!("show {file}"),
            move |c| {
                let mut pair = ImagePair {
                    path: file.clone(),
                    key: key.clone(),
                    old: None,
                    new: None,
                    sizes: [None; 2],
                    textures: None,
                };
                for (i, src) in sources(&key, &file).into_iter().enumerate() {
                    let bytes = match src {
                        None => None,
                        Some(None) => std::fs::read(root.join(&file)).ok(),
                        Some(Some(spec)) => match spec.split_once(':') {
                            Some(("", path)) => repo.show_index_file(path, c).ok(),
                            Some((rev, path)) => repo.show_file(rev, path, c).ok(),
                            None => None,
                        },
                    };
                    pair.sizes[i] = bytes.as_ref().map(Vec::len);
                    let img = bytes.as_deref().and_then(decode);
                    if i == 0 { pair.old = img } else { pair.new = img }
                }
                Job::Images(id, Ok(Box::new(pair)))
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_sources_per_diff_kind() {
        assert!(is_image("a/B.PNG") && !is_image("a.svgz") && !is_image("png"));
        assert_eq!(
            sources(&DiffKey::Untracked("x.png".into()), "x.png"),
            [None, Some(None)]
        );
        assert_eq!(
            sources(&DiffKey::Staged("x.png".into()), "x.png"),
            [Some(Some("HEAD:x.png".into())), Some(Some(":x.png".into()))]
        );
        assert_eq!(
            sources(&DiffKey::Compare("a".into(), None), "x.png"),
            [Some(Some("a:x.png".into())), Some(None)]
        );
    }

    #[test]
    fn decodes_png_and_rejects_garbage() {
        let mut buf = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255]))
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        let img = decode(buf.get_ref()).unwrap();
        assert_eq!(img.size, [3, 2]);
        assert!(decode(b"not an image").is_none());
    }
}
