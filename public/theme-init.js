(function () {
  var TWINS = {
    "light": { scheme: "light", twin: "amber-dark" },
    "amber-dark": { scheme: "dark", twin: "light" },
    "graphite-dark": { scheme: "dark", twin: "light" },
    "glacier-slate": { scheme: "light", twin: "deep-tide" },
    "deep-tide": { scheme: "dark", twin: "glacier-slate" },
    "lavender-meadow": { scheme: "light", twin: "aurora-night" },
    "aurora-night": { scheme: "dark", twin: "lavender-meadow" },
    "birch-paper": { scheme: "light", twin: "alpine-dusk" },
    "alpine-dusk": { scheme: "dark", twin: "birch-paper" },
    "sahara-dune": { scheme: "light", twin: "volcanic-basalt" },
    "volcanic-basalt": { scheme: "dark", twin: "sahara-dune" },
    "monsoon-moss": { scheme: "light", twin: "midnight-pine" },
    "midnight-pine": { scheme: "dark", twin: "monsoon-moss" },
    "fern-hollow": { scheme: "dark", twin: "monsoon-moss" }
  };
  try {
    var raw = localStorage.getItem("zhihui-matrix-prefs");
    var prefs = raw ? JSON.parse(raw) : {};
    var theme = TWINS[prefs.theme] ? prefs.theme : "light";
    var followSystem = typeof prefs.followSystem === "boolean" ? prefs.followSystem : true;
    var sysDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
    var meta = TWINS[theme];
    var resolvedTheme = theme;
    if (followSystem) {
      var targetScheme = sysDark ? "dark" : "light";
      if (meta.scheme !== targetScheme) {
        resolvedTheme = meta.twin;
      }
    }
    var resolvedScheme = TWINS[resolvedTheme].scheme;
    document.documentElement.setAttribute("data-theme", resolvedTheme);
    document.documentElement.setAttribute("data-mode", resolvedScheme);
  } catch (_) {}
})();
