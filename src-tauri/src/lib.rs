mod db;
mod tumblr;
mod download;

use db::{Db, BlogInfo, CullImage, Stats};
use download::DownloadResult;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{State, Window};

struct AppState {
    db: Db,
    client: reqwest::Client,
}

// --- Settings commands ---

#[tauri::command]
fn get_setting(state: State<'_, Mutex<AppState>>, key: String) -> Result<Option<String>, String> {
    state.lock().unwrap().db.get_setting(&key)
}

#[tauri::command]
fn set_setting(state: State<'_, Mutex<AppState>>, key: String, value: String) -> Result<(), String> {
    state.lock().unwrap().db.set_setting(&key, &value)
}

// --- Blog commands ---

#[tauri::command]
fn add_blog(state: State<'_, Mutex<AppState>>, blog_name: String) -> Result<(), String> {
    state.lock().unwrap().db.add_blog(&blog_name)
}

#[tauri::command]
fn remove_blog(state: State<'_, Mutex<AppState>>, blog_name: String) -> Result<(), String> {
    state.lock().unwrap().db.remove_blog(&blog_name)
}

#[tauri::command]
fn list_blogs(state: State<'_, Mutex<AppState>>) -> Result<Vec<BlogInfo>, String> {
    state.lock().unwrap().db.list_blogs()
}

// --- Fetch command ---

#[derive(Serialize)]
struct FetchResult {
    new_images: usize,
    total_blog_posts: i64,
}

#[tauri::command]
async fn fetch_blog_posts(
    state: State<'_, Mutex<AppState>>,
    blog_name: String,
) -> Result<FetchResult, String> {
    let (api_key, oldest_ts, client) = {
        let s = state.lock().unwrap();
        let api_key = s.db.get_setting("api_key")?
            .ok_or("No API key set. Add your key in Settings.")?;
        let blogs = s.db.list_blogs()?;
        let blog = blogs.iter().find(|b| b.blog_name == blog_name)
            .ok_or(format!("Blog '{}' not found", blog_name))?;
        (api_key, blog.oldest_timestamp, s.client.clone())
    };

    let mut total_new = 0usize;
    let mut before_ts = oldest_ts;
    let mut total_posts = 0i64;

    // Fetch up to 5 pages (100 posts), paginating backward via `before`
    for _ in 0..5 {
        let (tp, images) = tumblr::fetch_photo_posts(
            &client, &api_key, &blog_name, before_ts, 20
        ).await?;

        total_posts = tp;

        if images.is_empty() {
            break;
        }

        // Track the oldest timestamp in this batch for next `before` cursor
        let min_ts = images.iter().map(|(_, ts, _, _, _)| *ts).min();

        let new_count = {
            let s = state.lock().unwrap();
            s.db.insert_images(&blog_name, &images)?
        };
        total_new += new_count;

        // Set `before` to the oldest post's timestamp for the next page
        before_ts = min_ts;
    }

    {
        let s = state.lock().unwrap();
        s.db.update_blog_fetch(&blog_name, total_posts, before_ts)?;
    }

    Ok(FetchResult {
        new_images: total_new,
        total_blog_posts: total_posts,
    })
}

// --- Cull commands ---

#[tauri::command]
fn load_cull_batch(state: State<'_, Mutex<AppState>>, batch_size: Option<usize>) -> Result<Vec<CullImage>, String> {
    let size = batch_size.unwrap_or(100);
    state.lock().unwrap().db.load_cull_batch(size)
}

#[tauri::command]
fn keep_images(state: State<'_, Mutex<AppState>>, ids: Vec<i64>) -> Result<(), String> {
    state.lock().unwrap().db.keep_images(&ids)
}

#[tauri::command]
fn reject_remaining(state: State<'_, Mutex<AppState>>) -> Result<usize, String> {
    state.lock().unwrap().db.reject_remaining()
}

#[tauri::command]
async fn download_kept(
    state: State<'_, Mutex<AppState>>,
    window: Window,
) -> Result<DownloadResult, String> {
    let (images, save_dir, client) = {
        let s = state.lock().unwrap();
        let save_dir = s.db.get_setting("save_dir")?
            .ok_or("No save directory set. Set it in Settings.")?;
        let kept = s.db.get_kept_images_for_download()?;
        let imgs: Vec<(i64, String, i64, String)> = kept.iter().map(|img| {
            (img.id, img.blog_name.clone(), img.post_id, img.photo_url.clone())
        }).collect();
        (imgs, PathBuf::from(save_dir), s.client.clone())
    };

    let result = download::download_kept_images(&client, &window, &images, &save_dir).await;
    Ok(result)
}

#[tauri::command]
fn get_stats(state: State<'_, Mutex<AppState>>) -> Result<Stats, String> {
    state.lock().unwrap().db.get_stats()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db = Db::open().expect("Failed to open database");
    let client = reqwest::Client::new();
    let app_state = Mutex::new(AppState { db, client });

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            get_setting,
            set_setting,
            add_blog,
            remove_blog,
            list_blogs,
            fetch_blog_posts,
            load_cull_batch,
            keep_images,
            reject_remaining,
            download_kept,
            get_stats,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
