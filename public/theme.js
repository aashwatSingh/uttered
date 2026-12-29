// Runs before the first paint so the window never flashes the wrong theme.
(function () {
  var root = document.documentElement;
  var system = window.matchMedia("(prefers-color-scheme: dark)");
  var timer;
  function apply() {
    var choice = "system";
    try {
      choice = localStorage.getItem("uttered.theme") || "system";
    } catch (e) {
      // Storage can be blocked. The system theme is a fine answer then.
    }
    var theme = choice === "system" ? (system.matches ? "dark" : "light") : choice;
    if (root.dataset.theme === theme) return;
    // The first time there is nothing to fade from. Later, tokens.css fades every colour at once.
    if (root.dataset.theme) {
      root.dataset.fading = "";
      clearTimeout(timer);
      timer = setTimeout(function () {
        delete root.dataset.fading;
      }, 280);
    }
    root.dataset.theme = theme;
    window.dispatchEvent(new Event("uttered:shade"));
  }
  apply();
  if (system.addEventListener) system.addEventListener("change", apply);
  window.addEventListener("uttered:theme", apply);
  window.addEventListener("storage", apply);
})();
