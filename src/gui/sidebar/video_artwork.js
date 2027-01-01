// Loads the now-playing panel's video cover from its `data-url`, if there is one there, and plays it,
// silently and repeatedly, until it's removed. It's paused while it has `data-paused`, as the music
// is. It has `data-ready` once its first frame can be seen, which the stylesheet shows it by. Dioxus
// doesn't know of that or `data-started`, so it never removes them. Run each time a video cover is
// added.
//
// The video is read whole, into a `data:` URL. WebKitGTK can't play one from the app's own URLs, and
// while it can from a blob, it misreads it after seeking, which repeating the video does.
for (const video of document.querySelectorAll(".video-cover:not([data-started])")) {
  video.setAttribute("data-started", "");
  // Set here, as the attribute only applies to videos that are parsed with it.
  video.muted = true;
  video.playsInline = true;
  // Loads its first frame even while it's paused.
  video.preload = "auto";
  // A webview may not load any of it until it plays, even so.
  for (const name of ["loadeddata", "playing"]) {
    video.addEventListener(name, () => video.setAttribute("data-ready", ""));
  }
  // Shows the still cover again.
  video.addEventListener("error", () => video.removeAttribute("data-ready"));

  // Nothing is decoded while the music is paused or the window is hidden.
  const follow = () => {
    if (document.hidden || video.hasAttribute("data-paused")) {
      video.pause();
    } else if (video.hasAttribute("src")) {
      // Fails if it's removed or paused first, or can't be played, which the error event handles.
      video.play().catch(() => {});
    }
  };

  // Repeats from its first frame, whose time may not be 0, such as in videos cut from longer ones.
  // `loop` would go back to 0 even so, and WebKitGTK would then show the last frame until the first
  // one's time. It also stops if it seeks to before the first frame, so this is just after.
  let start = 0;
  video.addEventListener("loadeddata", () => {
    start = video.currentTime + 0.05;
  }, { once: true });
  video.addEventListener("ended", () => {
    video.currentTime = start;
    follow();
  });

  const abort = new AbortController();
  document.addEventListener("visibilitychange", follow, { signal: abort.signal });
  new MutationObserver(follow).observe(video, { attributes: true, attributeFilter: ["data-paused"] });
  // Frees the video once it's removed, rather than whenever it's next collected.
  const observer = new MutationObserver(() => {
    if (!video.isConnected) {
      observer.disconnect();
      abort.abort();
      video.removeAttribute("src");
      video.load();
    }
  });
  observer.observe(document.body, { childList: true, subtree: true });

  const load = async () => {
    const response = await fetch(video.dataset.url, { signal: abort.signal });
    // Most albums have none.
    if (!response.ok) {
      return;
    }
    const blob = await response.blob();
    const url = await new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result);
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(blob);
    });
    if (!abort.signal.aborted) {
      video.src = url;
      follow();
    }
  };
  load().catch((error) => {
    if (!abort.signal.aborted) {
      console.error(`can't load ${video.dataset.url}: ${error}`);
    }
  });
}
