// WebKitGTK only completes a drag that carries data, and Dioxus can't set any from Rust, because
// its DataTransfer setters do nothing on desktop. So every drag that starts without data gets some.
// This runs before Dioxus's handlers, which track the drag themselves.
window.addEventListener("dragstart", (event) => {
  if (event.dataTransfer && event.dataTransfer.types.length === 0) {
    event.dataTransfer.setData("text/plain", "music-player");
  }
}, true);
