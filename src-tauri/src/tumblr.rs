use serde::Deserialize;

#[derive(Deserialize)]
pub struct TumblrApiResponse {
    pub response: TumblrBlogResponse,
}

#[derive(Deserialize)]
pub struct TumblrBlogResponse {
    pub total_posts: i64,
    pub posts: Vec<TumblrPost>,
}

#[derive(Deserialize)]
pub struct TumblrPost {
    pub id: i64,
    pub timestamp: i64,
    pub photos: Option<Vec<TumblrPhoto>>,
}

#[derive(Deserialize)]
pub struct TumblrPhoto {
    pub original_size: TumblrPhotoSize,
}

#[derive(Deserialize)]
pub struct TumblrPhotoSize {
    pub url: String,
    pub width: i32,
    pub height: i32,
}

/// Fetch photo posts from a blog. Returns (total_posts, vec of (post_id, timestamp, url, width, height)).
pub async fn fetch_photo_posts(
    client: &reqwest::Client,
    api_key: &str,
    blog_name: &str,
    before: Option<i64>,
    limit: i64,
) -> Result<(i64, Vec<(i64, i64, String, Option<i32>, Option<i32>)>), String> {
    let mut url = format!(
        "https://api.tumblr.com/v2/blog/{}/posts/photo?api_key={}&limit={}",
        blog_name, api_key, limit
    );
    if let Some(ts) = before {
        url.push_str(&format!("&before={}", ts));
    }

    let resp = client.get(&url)
        .header("User-Agent", "TumblrCuller/0.1.0")
        .send()
        .await
        .map_err(|e| format!("Network error: {}", e))?;

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Invalid API key. Check your key at tumblr.com/oauth/apps".to_string());
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(format!("Blog '{}' not found", blog_name));
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err("Rate limited by Tumblr. Please wait a few minutes.".to_string());
    }
    if !status.is_success() {
        return Err(format!("Tumblr API error: {}", status));
    }

    let data: TumblrApiResponse = resp.json().await
        .map_err(|e| format!("Failed to parse response: {}", e))?;

    let total_posts = data.response.total_posts;
    let mut images = Vec::new();

    for post in data.response.posts {
        if let Some(photos) = post.photos {
            for photo in photos {
                images.push((
                    post.id,
                    post.timestamp,
                    photo.original_size.url,
                    Some(photo.original_size.width),
                    Some(photo.original_size.height),
                ));
            }
        }
    }

    Ok((total_posts, images))
}
