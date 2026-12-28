(function () {
  try {
    var pref = document.documentElement.getAttribute("data-pref");
    var cached = null;
    try {
      cached = localStorage.getItem("pure-note:theme");
    } catch {
      cached = null;
    }
    var theme = pref || cached || "system";
    if (theme !== "system" && theme !== "light" && theme !== "dark") theme = "system";
    var dark = theme === "dark";
    if (theme === "system") {
      try {
        dark = window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches;
      } catch {
        dark = false;
      }
    }
    document.documentElement.setAttribute("data-theme", dark ? "dark" : "light");
    var accent = document.documentElement.getAttribute("data-accent");
    if (!accent) {
      try {
        accent = localStorage.getItem("pure-note:accent");
      } catch {
        accent = null;
      }
    }
    if (["blue", "green", "purple", "orange", "pink", "red"].indexOf(accent) < 0) accent = "blue";
    document.documentElement.setAttribute("data-accent", accent);
  } catch {
    document.documentElement.setAttribute("data-theme", "light");
  }
})();
