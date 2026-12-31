// Dioxus applies its edits on an animation frame, and runs no tasks until they are applied. A hidden
// window gets no frames, so while it is hidden, timers stand in for them. Frames requested just
// before the page learns that it's hidden are run by timers too.
(() => {
  const pending = new Map();
  let next = 0;
  const run = (id) => {
    const callback = pending.get(id);
    if (callback) {
      pending.delete(id);
      callback(performance.now());
    }
  };
  const request = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (callback) => {
    const id = ++next;
    pending.set(id, callback);
    if (document.hidden) {
      setTimeout(() => run(id));
    } else {
      request(() => run(id));
    }
    return id;
  };
  window.cancelAnimationFrame = (id) => {
    pending.delete(id);
  };
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      for (const id of pending.keys()) {
        setTimeout(() => run(id));
      }
    }
  });
})();
