import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as dialogOpen } from '@tauri-apps/plugin-dialog';

// ─── Types ───
interface BlogInfo {
  blog_name: string;
  added_at: string;
  last_fetched_at: string | null;
  total_posts: number;
  oldest_timestamp: number | null;
  unseen_count: number;
  kept_count: number;
  rejected_count: number;
}

interface CullImage {
  id: number;
  blog_name: string;
  post_id: number;
  photo_url: string;
  width: number | null;
  height: number | null;
}

interface Stats {
  total: number;
  unseen: number;
  pending: number;
  kept: number;
  rejected: number;
}

interface FetchResult {
  new_images: number;
  total_blog_posts: number;
}

interface DownloadProgress {
  current: number;
  total: number;
  filename: string;
}

interface DownloadResult {
  downloaded: number;
  failed: number;
}

// ─── State ───
let currentBatch: CullImage[] = [];
const selectedIds = new Set<number>();

// ─── DOM refs ───
const settingsView = document.getElementById("settings-view")!;
const cullView = document.getElementById("cull-view")!;
const settingsBtn = document.getElementById("settings-btn")!;
const apiKeyInput = document.getElementById("api-key-input") as HTMLInputElement;
const saveApiKeyBtn = document.getElementById("save-api-key")!;
const saveDirDisplay = document.getElementById("save-dir-display")!;
const pickSaveDirBtn = document.getElementById("pick-save-dir")!;
const blogNameInput = document.getElementById("blog-name-input") as HTMLInputElement;
const addBlogBtn = document.getElementById("add-blog-btn")!;
const fetchAllBtn = document.getElementById("fetch-all-btn") as HTMLButtonElement;
const blogList = document.getElementById("blog-list")!;
const backToCullBtn = document.getElementById("back-to-cull")!;
const statsDisplay = document.getElementById("stats-display")!;
const imageGrid = document.getElementById("image-grid")!;
const emptyState = document.getElementById("empty-state")!;
const emptySettingsBtn = document.getElementById("empty-settings-btn")!;
const actionBar = document.getElementById("action-bar")!;
const selectedCount = document.getElementById("selected-count")!;
const saveNextBtn = document.getElementById("save-next-btn") as HTMLButtonElement;
const downloadOverlay = document.getElementById("download-overlay")!;
const downloadProgress = document.getElementById("download-progress") as HTMLProgressElement;
const downloadStatus = document.getElementById("download-status")!;
const tumblrLink = document.getElementById("tumblr-link")!;

// ─── View switching ───
function showSettings() {
  settingsView.classList.remove("hidden");
  cullView.classList.add("hidden");
  settingsBtn.classList.add("hidden");
  loadSettingsData();
}

function showCull() {
  settingsView.classList.add("hidden");
  cullView.classList.remove("hidden");
  settingsBtn.classList.remove("hidden");
  loadBatch();
}

// ─── Settings logic ───
async function loadSettingsData() {
  const apiKey = await invoke<string | null>("get_setting", { key: "api_key" });
  if (apiKey) apiKeyInput.value = apiKey;

  const saveDir = await invoke<string | null>("get_setting", { key: "save_dir" });
  saveDirDisplay.textContent = saveDir || "Not set";

  await refreshBlogTable();
}

async function refreshBlogTable() {
  const blogs = await invoke<BlogInfo[]>("list_blogs");
  blogList.innerHTML = "";

  for (const blog of blogs) {
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td>${esc(blog.blog_name)}</td>
      <td>${blog.total_posts}</td>
      <td>${blog.unseen_count}</td>
      <td>${blog.kept_count}</td>
      <td>${blog.rejected_count}</td>
      <td>
        <button class="fetch-btn" data-blog="${esc(blog.blog_name)}">Fetch</button>
        <button class="remove-btn" data-blog="${esc(blog.blog_name)}">Remove</button>
      </td>
    `;
    blogList.appendChild(tr);
  }

  // Wire fetch buttons
  blogList.querySelectorAll<HTMLButtonElement>(".fetch-btn").forEach(btn => {
    btn.addEventListener("click", async () => {
      const blogName = btn.dataset.blog!;
      btn.textContent = "";
      const spinner = document.createElement("span");
      spinner.className = "spinner";
      btn.appendChild(spinner);
      btn.disabled = true;

      try {
        const result = await invoke<FetchResult>("fetch_blog_posts", { blogName });
        btn.textContent = `+${result.new_images}`;
        setTimeout(() => { btn.textContent = "Fetch"; btn.disabled = false; }, 2000);
      } catch (e) {
        btn.textContent = "Error";
        alert(String(e));
        setTimeout(() => { btn.textContent = "Fetch"; btn.disabled = false; }, 2000);
      }

      await refreshBlogTable();
    });
  });

  // Wire remove buttons
  blogList.querySelectorAll<HTMLButtonElement>(".remove-btn").forEach(btn => {
    btn.addEventListener("click", async () => {
      const blogName = btn.dataset.blog!;
      await invoke("remove_blog", { blogName });
      await refreshBlogTable();
    });
  });
}

// ─── Cull logic ───
async function loadBatch() {
  selectedIds.clear();
  updateSelectedCount();

  try {
    currentBatch = await invoke<CullImage[]>("load_cull_batch", { batchSize: 100 });
  } catch (e) {
    statsDisplay.textContent = "Error loading batch";
    console.error(e);
    return;
  }

  const stats = await invoke<Stats>("get_stats");
  statsDisplay.textContent = `${stats.unseen} unseen | ${stats.kept} kept | ${stats.rejected} rejected | Batch: ${currentBatch.length} images`;

  imageGrid.innerHTML = "";

  if (currentBatch.length === 0) {
    emptyState.classList.remove("hidden");
    actionBar.classList.add("hidden");
    imageGrid.classList.add("hidden");
    return;
  }

  emptyState.classList.add("hidden");
  actionBar.classList.remove("hidden");
  imageGrid.classList.remove("hidden");

  for (const img of currentBatch) {
    const container = document.createElement("div");
    container.className = "thumb-container";
    container.dataset.id = String(img.id);

    const imgEl = document.createElement("img");
    imgEl.src = img.photo_url;
    imgEl.loading = "lazy";
    imgEl.alt = "";

    const check = document.createElement("div");
    check.className = "thumb-check";
    check.innerHTML = `<svg viewBox="0 0 24 24" fill="white"><path d="M9 16.2L4.8 12l-1.4 1.4L9 19 21 7l-1.4-1.4z"/></svg>`;

    const label = document.createElement("div");
    label.className = "thumb-blog-label";
    label.textContent = img.blog_name;

    container.appendChild(imgEl);
    container.appendChild(check);
    container.appendChild(label);

    container.addEventListener("click", () => {
      const id = img.id;
      if (selectedIds.has(id)) {
        selectedIds.delete(id);
        container.classList.remove("selected");
      } else {
        selectedIds.add(id);
        container.classList.add("selected");
      }
      updateSelectedCount();
    });

    imageGrid.appendChild(container);
  }
}

function updateSelectedCount() {
  selectedCount.textContent = `${selectedIds.size} selected`;
}

async function saveAndNext() {
  saveNextBtn.disabled = true;
  saveNextBtn.textContent = "Processing...";

  try {
    // 1. Mark selected as kept
    if (selectedIds.size > 0) {
      await invoke("keep_images", { ids: Array.from(selectedIds) });
    }

    // 2. Reject remaining
    await invoke<number>("reject_remaining");

    // 3. Download kept images
    if (selectedIds.size > 0) {
      downloadOverlay.classList.remove("hidden");
      downloadProgress.value = 0;
      downloadStatus.textContent = "Starting download...";

      const result = await invoke<DownloadResult>("download_kept");
      downloadOverlay.classList.add("hidden");

      if (result.failed > 0) {
        alert(`Downloaded ${result.downloaded}, failed ${result.failed}`);
      }
    }

    // 4. Load next batch
    await loadBatch();
  } catch (e) {
    alert(String(e));
    downloadOverlay.classList.add("hidden");
  }

  saveNextBtn.disabled = false;
  saveNextBtn.textContent = "Save & Next Batch";
}

// ─── Event listeners ───
settingsBtn.addEventListener("click", showSettings);
backToCullBtn.addEventListener("click", showCull);
emptySettingsBtn.addEventListener("click", showSettings);
saveNextBtn.addEventListener("click", saveAndNext);

saveApiKeyBtn.addEventListener("click", async () => {
  await invoke("set_setting", { key: "api_key", value: apiKeyInput.value });
});

pickSaveDirBtn.addEventListener("click", async () => {
  const dir = await dialogOpen({ directory: true, multiple: false });
  if (dir) {
    await invoke("set_setting", { key: "save_dir", value: dir });
    saveDirDisplay.textContent = dir as string;
  }
});

addBlogBtn.addEventListener("click", async () => {
  const name = blogNameInput.value.trim();
  if (!name) return;
  await invoke("add_blog", { blogName: name });
  blogNameInput.value = "";
  await refreshBlogTable();
});

blogNameInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") addBlogBtn.click();
});

fetchAllBtn.addEventListener("click", async () => {
  fetchAllBtn.disabled = true;
  fetchAllBtn.textContent = "Fetching...";
  const blogs = await invoke<BlogInfo[]>("list_blogs");
  for (const blog of blogs) {
    try {
      await invoke<FetchResult>("fetch_blog_posts", { blogName: blog.blog_name });
    } catch (e) {
      console.error(`Failed to fetch ${blog.blog_name}:`, e);
    }
  }
  await refreshBlogTable();
  fetchAllBtn.disabled = false;
  fetchAllBtn.textContent = "Fetch All";
});

tumblrLink.addEventListener("click", (e) => {
  e.preventDefault();
  navigator.clipboard.writeText("https://www.tumblr.com/oauth/apps");
  tumblrLink.textContent = "Copied URL!";
  setTimeout(() => { tumblrLink.textContent = "tumblr.com/oauth/apps"; }, 2000);
});

// Keyboard shortcut: Enter for save & next
document.addEventListener("keydown", (e) => {
  if (!settingsView.classList.contains("hidden")) return;
  if (e.key === "Enter" && currentBatch.length > 0) {
    saveAndNext();
  }
});

// Listen for download progress events
listen<DownloadProgress>("download-progress", (event) => {
  const { current, total, filename } = event.payload;
  downloadProgress.max = total;
  downloadProgress.value = current;
  downloadStatus.textContent = `${current}/${total} - ${filename}`;
});

// ─── Init ───
async function init() {
  const apiKey = await invoke<string | null>("get_setting", { key: "api_key" });
  if (!apiKey) {
    showSettings();
  } else {
    showCull();
  }
}

init();

// ─── Helpers ───
function esc(s: string): string {
  const d = document.createElement("div");
  d.textContent = s;
  return d.innerHTML;
}
