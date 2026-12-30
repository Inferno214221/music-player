// On phones, holding an item opens its menu once the finger lifts, unless it moved first. Android's
// WebView sends `contextmenu` as soon as an item has been held for long enough, and starts dragging
// it at the same time if it can be, such as to reorder the queue. So that event is held back, and
// sent again once the finger lifts. It's still handled at once, which is what makes the phone vibrate.
{
  // How far, in pixels, the finger can waver without moving.
  const WAVER = 16;
  // What is held, and where the finger was first seen to be since. Null if it moved, or none is.
  let held = null;
  let dragging = false;

  const moved = ({ clientX: x, clientY: y }) => {
    if (held) {
      held.from ??= { x, y };
      if (Math.hypot(x - held.from.x, y - held.from.y) > WAVER) {
        held = null;
      }
    }
  };

  const lifted = () => {
    const item = held;
    held = null;
    if (item) {
      // After whatever else handles the finger lifting, such as the end of the drag.
      setTimeout(() => item.target.dispatchEvent(new MouseEvent("contextmenu", {
        bubbles: true, cancelable: true, clientX: item.x, clientY: item.y,
      })));
    }
  };

  window.addEventListener("contextmenu", (event) => {
    // One sent again from here goes on to open the menu. Text fields keep the system's own.
    if (!event.isTrusted || event.target.closest("input, textarea")) {
      return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    held = { target: event.target, x: event.clientX, y: event.clientY, from: null };
  }, true);

  window.addEventListener("touchstart", () => {
    held = null;
    dragging = false;
  }, { capture: true, passive: true });
  window.addEventListener("touchmove", (event) => moved(event.touches[0]), { capture: true, passive: true });
  window.addEventListener("touchend", lifted, true);
  // Not captured, so that it's known whether the app prevented the drag.
  window.addEventListener("dragstart", (event) => {
    dragging = !event.defaultPrevented;
  });
  // A drag takes over from the touch, which is cancelled, as it is by scrolling.
  window.addEventListener("touchcancel", () => {
    if (!dragging) {
      held = null;
    }
  }, true);
  window.addEventListener("dragover", moved, true);
  window.addEventListener("dragend", lifted, true);
}
