// Zooms the open booklet page, by scrolling with Control held or by pinching, around the pointer or
// fingers. It's never smaller than the stylesheet fits it, which is without a width of its own.
// While it's larger, it has `data-zoomed`, which Dioxus doesn't know of, so it never removes it. Run
// each time a booklet page is added.
const booklet = document.querySelector(".booklet");
if (booklet) {
  // The largest that it can be, as a multiple of its actual size.
  const LARGEST = 4;
  // How quickly scrolling zooms, and the most that one event counts for, in pixels.
  const SPEED = 0.0025;
  const MOST = 100;
  // About how far a line is scrolled, where scrolling is measured in lines.
  const LINE = 40;

  // Found each time, as the image is replaced by a message if it can't be loaded.
  const loadedImage = () => {
    const image = booklet.querySelector(".booklet-image");
    return image?.naturalWidth ? image : null;
  };

  // How wide the image is when it's fitted, the same as the stylesheet makes it. Measured without
  // any scrollbars, which it only has while it's zoomed.
  const fittedWidth = (image) => {
    const style = getComputedStyle(booklet);
    const width = booklet.offsetWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    const height = booklet.offsetHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
    return Math.min(image.naturalWidth, width, height * image.naturalWidth / image.naturalHeight);
  };

  const resize = (image, width) => {
    if (width > fittedWidth(image)) {
      image.style.width = `${Math.min(width, image.naturalWidth * LARGEST)}px`;
      booklet.setAttribute("data-zoomed", "");
    } else {
      image.style.width = "";
      booklet.removeAttribute("data-zoomed");
    }
  };

  // The part of the image at a point of the window, as fractions of its size.
  const partAt = (image, { x, y }) => {
    const box = image.getBoundingClientRect();
    const fraction = (offset, size) => Math.min(Math.max(offset / size, 0), 1);
    return { x: fraction(x - box.left, box.width), y: fraction(y - box.top, box.height) };
  };

  // Resizes the image, then scrolls that part of it to the point, as far as it can be.
  const zoom = (image, width, part, point) => {
    resize(image, width);
    const box = image.getBoundingClientRect();
    booklet.scrollLeft += box.left + part.x * box.width - point.x;
    booklet.scrollTop += box.top + part.y * box.height - point.y;
  };

  booklet.addEventListener("wheel", (event) => {
    if (!event.ctrlKey) {
      return;
    }
    // Neither scrolls, nor zooms the whole interface.
    event.preventDefault();
    const image = loadedImage();
    if (image) {
      const pixels = event.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? event.deltaY : event.deltaY * LINE;
      const factor = Math.exp(-Math.min(Math.max(pixels, -MOST), MOST) * SPEED);
      const point = { x: event.clientX, y: event.clientY };
      zoom(image, image.getBoundingClientRect().width * factor, partAt(image, point), point);
    }
  }, { passive: false });

  // Where two fingers are: the point between them, and how far apart they are.
  const fingers = ([first, second]) => ({
    point: { x: (first.clientX + second.clientX) / 2, y: (first.clientY + second.clientY) / 2 },
    apart: Math.hypot(first.clientX - second.clientX, first.clientY - second.clientY),
  });

  // How the current pinch started, if there is one.
  let pinch = null;

  // Starts or ends a pinch as fingers are added or lifted.
  const follow = (event) => {
    const image = event.touches.length === 2 ? loadedImage() : null;
    if (!image) {
      pinch = null;
      return;
    }
    const { point, apart } = fingers(event.touches);
    pinch = {
      // Never 0, which it's divided by.
      apart: Math.max(apart, 1),
      width: image.getBoundingClientRect().width,
      part: partAt(image, point),
    };
  };

  for (const name of ["touchstart", "touchend", "touchcancel"]) {
    booklet.addEventListener(name, follow, { passive: true });
  }
  booklet.addEventListener("touchmove", (event) => {
    const image = pinch && event.touches.length === 2 ? loadedImage() : null;
    if (image) {
      // Otherwise, it would scroll as well. It can't be stopped once it has started.
      if (event.cancelable) {
        event.preventDefault();
      }
      const { point, apart } = fingers(event.touches);
      zoom(image, pinch.width * apart / pinch.apart, pinch.part, point);
    }
  }, { passive: false });

  // Fits it again if it's no longer larger than that, once the window is resized or the image has
  // changed.
  const refit = () => {
    const image = loadedImage();
    if (image?.style.width) {
      resize(image, parseFloat(image.style.width));
    }
  };
  new ResizeObserver(refit).observe(booklet);
  // Images' load events don't bubble.
  booklet.addEventListener("load", refit, true);
}
