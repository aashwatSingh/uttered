// Runs before the first paint so the window never flashes the wrong theme.
(function () {
  var root = document.documentElement;
  var dark = window.matchMedia("(prefers-color-scheme: dark)");
  function apply() {
    var choice = "system";
    try {
      choice = localStorage.getItem("uttered.theme") || "system";
    } catch (e) {
      // Storage can be blocked. The system theme is a fine answer then.
    }
    root.dataset.theme = choice === "system" ? (dark.matches ? "dark" : "light") : choice;
  }
  apply();
  if (dark.addEventListener) dark.addEventListener("change", apply);
  window.addEventListener("uttered:theme", apply);
  window.addEventListener("storage", apply);
})();
