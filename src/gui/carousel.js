// Marks the line of the open lyrics page that is nearest the page's centre with `data-centred`, for
// as long as the page exists. Dioxus doesn't know of the attribute, so it never removes it. Run each
// time a page's lines are added.
const page = document.querySelector(".page.lyrics");
if (page) {
  // Gaps between verses are passed over, as nothing would look like the largest line.
  const lines = [...page.querySelectorAll(".lines > li:not(.verse-gap)")];
  let centred = null;
  const update = () => {
    const bounds = page.getBoundingClientRect();
    const centre = bounds.top + bounds.height / 2;
    let nearest = null;
    let least = Infinity;
    for (const line of lines) {
      // Lines are scaled about their own centres, so this is the same whichever is the largest.
      const { top, bottom } = line.getBoundingClientRect();
      const distance = Math.abs((top + bottom) / 2 - centre);
      if (distance < least) {
        nearest = line;
        least = distance;
      }
    }
    if (nearest !== centred) {
      centred?.removeAttribute("data-centred");
      nearest?.setAttribute("data-centred", "");
      centred = nearest;
    }
  };
  page.addEventListener("scroll", update);
  // Also runs straight away. Lines move without scrolling when they wrap differently.
  const observer = new ResizeObserver(update);
  observer.observe(page);
  observer.observe(page.querySelector(".lines"));
}
