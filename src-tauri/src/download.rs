use std::path::{Path, PathBuf};
use tauri::{Emitter, Window};
use serde::Serialize;

#[derive(Clone, Serialize)]
pub struct DownloadProgress {
    pub current: usize,
    pub total: usize,
    pub filename: String,
}

#[derive(Serialize)]
pub struct DownloadResult {
    pub downloaded: usize,
    pub failed: usize,
}

pub async fn download_image(
    client: &reqwest::Client,
    url: &str,
    save_dir: &Path,
    blog_name: &str,
    post_id: i64,
    index: usize,
) -> Result<PathBuf, String> {
    let blog_dir = save_dir.join(blog_name);
    tokio::fs::create_dir_all(&blog_dir).await.map_err(|e| e.to_string())?;

    // Extract extension from URL
    let ext = url.rsplit('.')
        .next()
        .and_then(|e| {
            let e = e.split('?').next().unwrap_or(e);
            if ["jpg", "jpeg", "png", "gif", "webp", "bmp"].contains(&e) {
                Some(e.to_string())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "jpg".to_string());

    let filename = format!("{}_{}.{}", post_id, index, ext);
    let filepath = blog_dir.join(&filename);

    // Skip if already downloaded
    if filepath.exists() {
        return Ok(filepath);
    }

    let bytes = client.get(url)
        .header("User-Agent", "TumblrCuller/0.1.0")
        .send()
        .await
        .map_err(|e| format!("Download error: {}", e))?
        .bytes()
        .await
        .map_err(|e| format!("Read error: {}", e))?;

    tokio::fs::write(&filepath, &bytes).await.map_err(|e| e.to_string())?;

    Ok(filepath)
}

pub async fn download_kept_images(
    client: &reqwest::Client,
    window: &Window,
    images: &[(i64, String, i64, String)], // (id, blog_name, post_id, photo_url)
    save_dir: &Path,
) -> DownloadResult {
    let total = images.len();
    let mut downloaded = 0usize;
    let mut failed = 0usize;

    for (i, (_id, blog_name, post_id, url)) in images.iter().enumerate() {
        let _ = window.emit("download-progress", DownloadProgress {
            current: i + 1,
            total,
            filename: format!("{}_{}", blog_name, post_id),
        });

        match download_image(client, url, save_dir, blog_name, *post_id, 0).await {
            Ok(_) => downloaded += 1,
            Err(_) => failed += 1,
        }
    }

    DownloadResult { downloaded, failed }
}
