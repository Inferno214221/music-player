// Zooms the open booklet page, by scrolling with Control held or by pinching, around the pointer or
// fingers, and moves it while it's zoomed, by scrolling or dragging. It's never smaller than the
// stylesheet fits it. While it's larger, it has `data-zoomed`, which Dioxus doesn't know of, so it
// never removes it. Run each time a booklet page is added.
//
// The page isn't scrolled to move the image, as the webview can draw the image's new size before how
// far it's scrolled, which would make it jump. Its size and position are both styles instead, so
// they're always drawn together.
const booklet = document.querySelector(".booklet");
if (booklet) {
  // The largest that it can be, as a multiple of its actual size.
  const LARGEST = 4;
  // How quickly scrolling zooms, and the most that one event counts for, in pixels.
  const SPEED = 0.0025;
  const MOST = 100;
  // About how far a line is scrolled, where scrolling is measured in lines.
  const LINE = 40;

  // The image's width, and where its top left is within the page, or null while it's fitted.
  let view = null;

  // Found each time, as the image is replaced by a message if it can't be loaded.
  const loadedImage = () => {
    const image = booklet.querySelector(".booklet-image");
    return image?.naturalWidth ? image : null;
  };

  // The room that the image is fitted within along one side of the page: where it starts and its size.
  const room = (size, before, after) => {
    const start = parseFloat(before);
    return { start, size: size - start - parseFloat(after) };
  };

  // Where the image is along one side. It's centred if it's smaller than the room, and otherwise
  // never leaves any of it empty.
  const within = (position, size, { start, size: available }) => size <= available
    ? start + (available - size) / 2
    : Math.min(Math.max(position, start + available - size), start);

  // Shows the image at a width and position, as near as it can be, or fits it.
  const show = (image, width, x, y) => {
    const style = getComputedStyle(booklet);
    const across = room(booklet.clientWidth, style.paddingLeft, style.paddingRight);
    const down = room(booklet.clientHeight, style.paddingTop, style.paddingBottom);
    const shape = image.naturalHeight / image.naturalWidth;
    // The same as the stylesheet makes it.
    const fitted = Math.min(image.naturalWidth, across.size, down.size / shape);
    if (width <= fitted) {
      view = null;
      image.style.width = "";
      image.style.transform = "";
      booklet.removeAttribute("data-zoomed");
      return;
    }
    view = { width, x: within(x, width, across), y: within(y, width * shape, down) };
    image.style.width = `${view.width}px`;
    image.style.transform = `translate(${view.x}px, ${view.y}px)`;
    booklet.setAttribute("data-zoomed", "");
  };

  // The point between one or two pointers or fingers, and how far apart they are.
  const between = (points) => {
    const [first, second = first] = points;
    return {
      x: (first.clientX + second.clientX) / 2,
      y: (first.clientY + second.clientY) / 2,
      // Never 0, as it's divided by.
      apart: Math.max(Math.hypot(first.clientX - second.clientX, first.clientY - second.clientY), 1),
    };
  };

  // Takes hold of the part of the image at some points, as fractions of its size.
  const hold = (image, points) => {
    const { x, y, apart } = between(points);
    const box = image.getBoundingClientRect();
    return { apart, width: box.width, x: (x - box.left) / box.width, y: (y - box.top) / box.height };
  };

  // Moves the part of the image that is held to where the points are now, zooming by how much
  // further apart they are, and by `factor`.
  const move = (image, held, points, factor = 1) => {
    const { x, y, apart } = between(points);
    const page = booklet.getBoundingClientRect();
    const width = Math.min(held.width * factor * apart / held.apart, image.naturalWidth * LARGEST);
    const height = width * image.naturalHeight / image.naturalWidth;
    show(image, width, x - page.left - held.x * width, y - page.top - held.y * height);
  };

  // What the mouse and fingers each hold, if anything.
  let dragged = null;
  let touched = null;

  booklet.addEventListener("wheel", (event) => {
    const image = loadedImage();
    if (event.ctrlKey) {
      // Otherwise, it could zoom the whole interface.
      event.preventDefault();
    }
    if (!image || !(event.ctrlKey || view)) {
      return;
    }
    event.preventDefault();
    const unit = event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? 1 : LINE;
    let [across, down] = [event.deltaX * unit, event.deltaY * unit];
    if (event.ctrlKey) {
      const factor = Math.exp(-Math.min(Math.max(down, -MOST), MOST) * SPEED);
      move(image, hold(image, [event]), [event], factor);
    } else {
      // Some webviews leave it to the page to scroll sideways with Shift.
      if (event.shiftKey && across === 0) {
        [across, down] = [down, 0];
      }
      show(image, view.width, view.x - across, view.y - down);
    }
    // A drag carries on from where the image is now.
    dragged &&= hold(image, [event]);
  }, { passive: false });

  booklet.addEventListener("pointerdown", (event) => {
    const image = loadedImage();
    if (image && view && event.pointerType === "mouse" && event.button === 0) {
      dragged = hold(image, [event]);
      booklet.setPointerCapture(event.pointerId);
    }
  });
  booklet.addEventListener("pointermove", (event) => {
    const image = loadedImage();
    if (image && dragged && event.pointerType === "mouse") {
      move(image, dragged, [event]);
    }
  });
  for (const name of ["pointerup", "pointercancel"]) {
    booklet.addEventListener(name, () => {
      dragged = null;
    });
  }
  // Images can otherwise be dragged out of the window.
  booklet.addEventListener("dragstart", (event) => event.preventDefault());

  // Two fingers zoom, and one moves the image while it's zoomed. Otherwise, one is left to scroll
  // between a phone's panes. Starts again as fingers are added or lifted.
  const touch = (event) => {
    const image = loadedImage();
    const count = event.touches.length;
    touched = image && (count === 2 || (count === 1 && view)) ? hold(image, event.touches) : null;
  };
  for (const name of ["touchstart", "touchend", "touchcancel"]) {
    booklet.addEventListener(name, touch, { passive: true });
  }
  booklet.addEventListener("touchmove", (event) => {
    const image = loadedImage();
    if (image && touched) {
      // It can't be stopped from scrolling the panes once it has started to.
      if (event.cancelable) {
        event.preventDefault();
      }
      move(image, touched, event.touches);
    }
  }, { passive: false });

  // Keeps it in place once the window is resized or the image has changed.
  const refresh = () => {
    const image = loadedImage();
    if (image && view) {
      show(image, Math.min(view.width, image.naturalWidth * LARGEST), view.x, view.y);
    }
  };
  new ResizeObserver(refresh).observe(booklet);
  // Images' load events don't bubble.
  booklet.addEventListener("load", refresh, true);
}
