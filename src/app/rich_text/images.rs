//! Pictures in descriptions: storing them in the data folder, finding the ones nothing refers to any more, and
//! showing them (decoded on a worker thread and cached as textures).

use crate::model::{new_id, Data};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::{imageops::FilterType, DynamicImage, ImageFormat, RgbaImage};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Files above this size are refused.
pub const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// Longer sides are scaled down to this many pixels.
pub const MAX_SIDE: u32 = 2560;
pub const EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

#[derive(Debug, PartialEq, Eq)]
pub enum ImportError {
    TooBig,
    Unsupported,
    Failed,
}

pub fn task_dir(dir: &Path, task_id: &str) -> PathBuf {
    dir.join("attachments").join(task_id)
}

/// The path written into the Markdown: relative to the data folder, with forward slashes.
pub fn rel_path(task_id: &str, file: &str) -> String {
    format!("attachments/{task_id}/{file}")
}

/// The file a stored path points to. Anything that could leave the attachments folder gives `None`.
pub fn resolve(dir: &Path, rel: &str) -> Option<PathBuf> {
    let ok = rel.starts_with("attachments/") && !rel.contains("..") && !rel.contains('\\') && !rel.contains(':') && !rel.contains("//");
    ok.then(|| dir.join(rel))
}

pub fn is_image_name(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    EXTENSIONS.contains(&ext.as_str())
}

/// Size after scaling so that neither side passes `max`, keeping the proportions.
pub fn fit_size(w: u32, h: u32, max: u32) -> (u32, u32) {
    if w <= max && h <= max {
        return (w, h);
    }
    let k = max as f64 / w.max(h) as f64;
    (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1))
}

fn fit(img: DynamicImage) -> (DynamicImage, bool) {
    let (w, h) = (img.width(), img.height());
    let (nw, nh) = fit_size(w, h, MAX_SIDE);
    if (nw, nh) == (w, h) {
        return (img, false);
    }
    (img.resize_exact(nw, nh, FilterType::Lanczos3), true)
}

fn store(dir: &Path, task_id: &str, bytes: &[u8], ext: &str) -> Result<String, ImportError> {
    let folder = task_dir(dir, task_id);
    std::fs::create_dir_all(&folder).map_err(|_| ImportError::Failed)?;
    let name = format!("{}.{ext}", new_id());
    std::fs::write(folder.join(&name), bytes).map_err(|_| ImportError::Failed)?;
    Ok(rel_path(task_id, &name))
}

fn encode(img: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>, ImportError> {
    let mut out = Cursor::new(Vec::new());
    let r = match format {
        ImageFormat::Jpeg => DynamicImage::ImageRgb8(img.to_rgb8()).write_to(&mut out, ImageFormat::Jpeg),
        _ => img.write_to(&mut out, ImageFormat::Png),
    };
    r.map_err(|_| ImportError::Failed)?;
    Ok(out.into_inner())
}

/// Copies a picture file into the task's attachments. Big pictures are scaled down. Returns the stored path.
pub fn import_file(dir: &Path, task_id: &str, src: &Path) -> Result<String, ImportError> {
    let name = src.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !is_image_name(name) {
        return Err(ImportError::Unsupported);
    }
    let meta = std::fs::metadata(src).map_err(|_| ImportError::Failed)?;
    if meta.len() > MAX_BYTES {
        return Err(ImportError::TooBig);
    }
    let bytes = std::fs::read(src).map_err(|_| ImportError::Failed)?;
    let ext = name.rsplit('.').next().unwrap_or("png").to_lowercase();
    let img = image::load_from_memory(&bytes).map_err(|_| ImportError::Unsupported)?;
    let (img, scaled) = fit(img);
    if !scaled {
        return store(dir, task_id, &bytes, &ext);
    }
    if ext == "jpg" || ext == "jpeg" {
        let out = encode(&img, ImageFormat::Jpeg)?;
        return store(dir, task_id, &out, "jpg");
    }
    let out = encode(&img, ImageFormat::Png)?;
    store(dir, task_id, &out, "png")
}

/// Stores pixels (a picture from the clipboard) as a PNG.
pub fn import_rgba(dir: &Path, task_id: &str, width: u32, height: u32, rgba: Vec<u8>) -> Result<String, ImportError> {
    let img = RgbaImage::from_raw(width, height, rgba).ok_or(ImportError::Failed)?;
    let (img, _) = fit(DynamicImage::ImageRgba8(img));
    let out = encode(&img, ImageFormat::Png)?;
    if out.len() as u64 > MAX_BYTES {
        return Err(ImportError::TooBig);
    }
    store(dir, task_id, &out, "png")
}

/// A clipboard picture from egui, as stored pixels.
pub fn import_color_image(dir: &Path, task_id: &str, img: &ColorImage) -> Result<String, ImportError> {
    let mut rgba = Vec::with_capacity(img.pixels.len() * 4);
    for p in &img.pixels {
        rgba.extend_from_slice(&p.to_srgba_unmultiplied());
    }
    import_rgba(dir, task_id, img.size[0] as u32, img.size[1] as u32, rgba)
}

// ───────────────────────── cleaning up ─────────────────────────

/// Every picture path any task, subtask or trashed task refers to.
pub fn referenced(data: &Data) -> HashSet<String> {
    let mut set = HashSet::new();
    let texts = data.tasks.iter().map(|t| &t.description).chain(data.trash.iter().flat_map(|e| e.tasks.iter().map(|t| &t.description)));
    for d in texts {
        if d.contains("](") {
            set.extend(super::blocks::image_paths(d));
        }
    }
    set
}

/// Files in the task's folder that no description refers to.
pub fn unreferenced(dir: &Path, task_id: &str, used: &HashSet<String>) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(task_dir(dir, task_id)) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.path().is_file())
        .filter(|e| !used.contains(&rel_path(task_id, &e.file_name().to_string_lossy())))
        .map(|e| e.path())
        .collect()
}

/// Deletes the task's pictures that nothing refers to any more (when its page closes). The folder goes with the
/// last picture.
pub fn sweep_task(dir: &Path, task_id: &str, data: &Data) {
    let used = referenced(data);
    for f in unreferenced(dir, task_id, &used) {
        let _ = std::fs::remove_file(f);
    }
    let _ = std::fs::remove_dir(task_dir(dir, task_id));
}

/// Deletes the folder of tasks that are gone for good. A picture another task (a duplicate) still shows stays.
pub fn remove_tasks(dir: &Path, task_ids: &[String], data: &Data) {
    for id in task_ids {
        sweep_task(dir, id, data);
    }
}

/// Ids of every task in the Trash (the deleted tasks and their subtasks).
pub fn trashed_ids(data: &Data) -> Vec<String> {
    data.trash.iter().flat_map(|e| e.tasks.iter().map(|t| t.id.clone())).collect()
}

/// The ids that were in the Trash before and are neither there nor among the tasks now.
pub fn gone_for_good(before: &[String], data: &Data) -> Vec<String> {
    let now: HashSet<String> = trashed_ids(data).into_iter().chain(data.tasks.iter().map(|t| t.id.clone())).collect();
    before.iter().filter(|id| !now.contains(*id)).cloned().collect()
}

// ───────────────────────── showing ─────────────────────────

/// The pixels of a picture file, in full size.
pub fn read_pixels(path: &Path) -> Option<ColorImage> {
    let rgba = image::open(path).ok()?.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

#[derive(Clone)]
pub enum Tex {
    Loading,
    Ready(TextureHandle),
    Failed,
}

/// Decoded pictures by path. One cache lives in the egui context.
#[derive(Default)]
pub struct ImageCache {
    map: Mutex<HashMap<PathBuf, Tex>>,
}

impl ImageCache {
    pub fn of(ctx: &egui::Context) -> Arc<ImageCache> {
        let id = egui::Id::unique("planora-image-cache");
        if let Some(c) = ctx.data(|d| d.get_temp::<Arc<ImageCache>>(id)) {
            return c;
        }
        let c = Arc::new(ImageCache::default());
        ctx.data_mut(|d| d.insert_temp(id, c.clone()));
        c
    }

    /// The texture of a file. The first call starts decoding in the background and returns `Loading`.
    pub fn get(self: &Arc<Self>, ctx: &egui::Context, path: &Path) -> Tex {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = map.get(path) {
            return t.clone();
        }
        map.insert(path.to_path_buf(), Tex::Loading);
        let (cache, ctx, path) = (self.clone(), ctx.clone(), path.to_path_buf());
        std::thread::spawn(move || {
            let tex = match read_pixels(&path) {
                Some(color) => Tex::Ready(ctx.load_texture(path.to_string_lossy(), color, TextureOptions::LINEAR)),
                None => Tex::Failed,
            };
            cache.map.lock().unwrap_or_else(|e| e.into_inner()).insert(path, tex);
            ctx.request_repaint();
        });
        Tex::Loading
    }

}

/// For a copied task: copies the pictures the description points to into the new task's folder and returns the
/// description with the paths rewritten. A picture that cannot be copied keeps its old path.
pub fn copy_pictures(dir: &Path, from_id: &str, to_id: &str, description: &str) -> String {
    let prefix = format!("attachments/{from_id}/");
    let mut out = String::with_capacity(description.len());
    let mut rest = description;
    while let Some(i) = rest.find(&prefix) {
        out.push_str(&rest[..i]);
        let tail = &rest[i + prefix.len()..];
        let end = tail.find(|c: char| c == ')' || c.is_whitespace() || c == '"').unwrap_or(tail.len());
        let file = &tail[..end];
        let copied = !file.is_empty()
            && !file.contains(['/', '\\'])
            && file != ".."
            && std::fs::create_dir_all(task_dir(dir, to_id)).is_ok()
            && std::fs::copy(task_dir(dir, from_id).join(file), task_dir(dir, to_id).join(file)).is_ok();
        out.push_str(&if copied { rel_path(to_id, "") } else { prefix.clone() });
        out.push_str(file);
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// Opens a picture in the system viewer.
pub fn open_in_viewer(path: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new(if cfg!(target_os="macos") { "/usr/bin/open" } else { "xdg-open" }).arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Profile, Task, TrashEntry};
    use chrono::NaiveDate;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("planora-img-{name}-{}", new_id()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn now() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 12).unwrap().and_hms_opt(9, 0, 0).unwrap()
    }

    fn task(id: &str, desc: &str) -> Task {
        let mut t = Task::new(Profile::Personal, id, now());
        t.id = id.into();
        t.description = desc.into();
        t
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255]));
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(img).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn copied_pictures_get_their_own_files_and_paths() {
        let dir = tmp("copy");
        let src = dir.join("a.png");
        std::fs::write(&src, png(8, 8)).unwrap();
        let rel = import_file(&dir, "old", &src).unwrap();
        let desc = format!("text\n\n![]({rel})\n\n![]({rel})");
        let out = copy_pictures(&dir, "old", "new", &desc);
        let new_rel = rel.replace("attachments/old/", "attachments/new/");
        assert_eq!(out, desc.replace(&rel, &new_rel));
        assert!(dir.join(&new_rel).exists() && dir.join(&rel).exists());
        // Deleting the original does not touch the copy.
        std::fs::remove_dir_all(task_dir(&dir, "old")).unwrap();
        assert!(dir.join(&new_rel).exists());
        // A missing file keeps its old path.
        assert_eq!(copy_pictures(&dir, "old", "n2", "![](attachments/old/none.png)"), "![](attachments/old/none.png)");
    }

    #[test]
    fn big_pictures_shrink_with_their_proportions() {
        assert_eq!(fit_size(100, 50, 2560), (100, 50));
        assert_eq!(fit_size(2560, 1000, 2560), (2560, 1000));
        assert_eq!(fit_size(5120, 2560, 2560), (2560, 1280));
        assert_eq!(fit_size(1000, 4000, 2560), (640, 2560));
        let (w, h) = fit_size(10_000, 1, 2560);
        assert_eq!((w, h), (2560, 1));
    }

    #[test]
    fn a_small_file_is_copied_as_it_is_and_a_big_one_is_scaled() {
        let dir = tmp("import");
        let src = dir.join("small.png");
        std::fs::write(&src, png(64, 32)).unwrap();
        let rel = import_file(&dir, "t1", &src).unwrap();
        assert!(rel.starts_with("attachments/t1/") && rel.ends_with(".png"));
        assert_eq!(std::fs::read(dir.join(&rel)).unwrap(), std::fs::read(&src).unwrap());

        let big = dir.join("big.png");
        std::fs::write(&big, png(3000, 1500)).unwrap();
        let rel = import_file(&dir, "t1", &big).unwrap();
        let out = image::open(dir.join(&rel)).unwrap();
        assert_eq!((out.width(), out.height()), (2560, 1280));
    }

    #[test]
    fn unsupported_or_huge_files_are_refused() {
        let dir = tmp("refuse");
        let txt = dir.join("a.txt");
        std::fs::write(&txt, "hi").unwrap();
        assert_eq!(import_file(&dir, "t1", &txt), Err(ImportError::Unsupported));
        let fake = dir.join("fake.png");
        std::fs::write(&fake, "not a picture").unwrap();
        assert_eq!(import_file(&dir, "t1", &fake), Err(ImportError::Unsupported));
        let huge = dir.join("huge.png");
        std::fs::write(&huge, vec![0u8; MAX_BYTES as usize + 1]).unwrap();
        assert_eq!(import_file(&dir, "t1", &huge), Err(ImportError::TooBig));
        assert!(!task_dir(&dir, "t1").exists());
    }

    #[test]
    fn clipboard_pixels_are_stored_as_png() {
        let dir = tmp("clip");
        let img = ColorImage::from_rgba_unmultiplied([4, 2], &[200u8; 4 * 2 * 4]);
        let rel = import_color_image(&dir, "t9", &img).unwrap();
        assert!(rel.ends_with(".png"));
        let back = image::open(dir.join(rel)).unwrap();
        assert_eq!((back.width(), back.height()), (4, 2));
    }

    #[test]
    fn paths_that_leave_the_attachments_folder_are_not_resolved() {
        let dir = Path::new("data");
        assert!(resolve(dir, "attachments/t/a.png").is_some());
        for bad in ["../a.png", "attachments/../x", "/etc/passwd", "C:/x.png", "attachments\\t\\a.png", "other/a.png"] {
            assert!(resolve(dir, bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn files_without_a_link_are_found_and_swept_when_the_page_closes() {
        let dir = tmp("sweep");
        let folder = task_dir(&dir, "a");
        std::fs::create_dir_all(&folder).unwrap();
        for f in ["keep.png", "drop.png"] {
            std::fs::write(folder.join(f), b"x").unwrap();
        }
        let mut data = Data { version: 1, projects: vec![], tasks: vec![task("a", "text\n\n![](attachments/a/keep.png)")], trash: vec![] };
        let used = referenced(&data);
        let loose = unreferenced(&dir, "a", &used);
        assert_eq!(loose.len(), 1);
        assert!(loose[0].ends_with("drop.png"));
        sweep_task(&dir, "a", &data);
        assert!(folder.join("keep.png").exists() && !folder.join("drop.png").exists());
        // Once nothing refers to the last file the folder goes, too.
        data.tasks[0].description.clear();
        sweep_task(&dir, "a", &data);
        assert!(!folder.exists());
    }

    #[test]
    fn a_trashed_task_keeps_its_pictures_and_a_duplicate_keeps_the_originals() {
        let dir = tmp("trash");
        let folder = task_dir(&dir, "a");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("p.png"), b"x").unwrap();
        let link = "![](attachments/a/p.png)";
        let entry = TrashEntry { id: "a".into(), deleted_at: now(), tasks: vec![task("a", link)], index: 0, project_name: None, parent_title: None };
        let mut data = Data { version: 1, projects: vec![], tasks: vec![], trash: vec![entry] };
        sweep_task(&dir, "a", &data);
        assert!(folder.join("p.png").exists(), "the Trash still refers to it");
        // Emptying the Trash removes the folder of the tasks that are gone for good.
        let before = trashed_ids(&data);
        data.trash.clear();
        let gone = gone_for_good(&before, &data);
        assert_eq!(gone, ["a"]);
        remove_tasks(&dir, &gone, &data);
        assert!(!folder.exists());
        // A copy that points at the same picture keeps it alive.
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("p.png"), b"x").unwrap();
        data.tasks.push(task("copy", link));
        remove_tasks(&dir, &["a".to_string()], &data);
        assert!(folder.join("p.png").exists());
    }

    #[test]
    fn a_restored_task_is_not_reported_as_gone() {
        let before = vec!["a".to_string()];
        let data = Data { version: 1, projects: vec![], tasks: vec![task("a", "")], trash: vec![] };
        assert!(gone_for_good(&before, &data).is_empty());
    }
}
