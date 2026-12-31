// Marks the line of the open lyrics page that is nearest the page's centre with `data-centred`, and
// keeps the line numbered by the list's `data-current`, if it has one, in the centre, for as long as
// the page exists. Dioxus doesn't know of `data-centred`, so it never removes it. Run each time a
// page's lines are added.
const page = document.querySelector(".page.lyrics");
const list = page?.querySelector(".lines");
if (list) {
  // Gaps between verses are passed over, as nothing would look like the largest line.
  const lines = [...list.querySelectorAll(":scope > li:not(.verse-gap)")];
  let centred = null;

  // How far a line's centre is below the page's. Lines are scaled about their own centres, so this
  // is the same whichever is the largest.
  const distance = (line) => {
    const outer = page.getBoundingClientRect();
    const inner = line.getBoundingClientRect();
    return (inner.top + inner.bottom - outer.top - outer.bottom) / 2;
  };

  const mark = () => {
    let nearest = null;
    let least = Infinity;
    for (const line of lines) {
      const away = Math.abs(distance(line));
      if (away < least) {
        nearest = line;
        least = away;
      }
    }
    if (nearest !== centred) {
      centred?.removeAttribute("data-centred");
      nearest?.setAttribute("data-centred", "");
      centred = nearest;
    }
  };

  // Scrolls the current line to the centre, if one is followed. Only the page is scrolled, unlike
  // with scrollIntoView, which would also scroll between a phone's panes.
  const follow = (behavior) => {
    const index = list.getAttribute("data-current");
    const line = index === null ? null : list.children[Number(index)];
    if (line) {
      page.scrollTo({ top: page.scrollTop + distance(line), behavior });
    }
  };

  page.addEventListener("scroll", mark);
  // A hidden window may not animate, which would leave the page behind.
  new MutationObserver(() => follow(document.hidden ? "instant" : "smooth"))
    .observe(list, { attributes: true, attributeFilter: ["data-current"] });
  // Also runs straight away. Lines move without scrolling when they wrap differently.
  const observer = new ResizeObserver(() => {
    follow("instant");
    mark();
  });
  observer.observe(page);
  observer.observe(list);
}
