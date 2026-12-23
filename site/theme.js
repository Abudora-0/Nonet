// Loaded in the head so the page never flashes the wrong theme.
(function () {
  var root = document.documentElement;
  var stored = null;
  try { stored = localStorage.getItem("nonet-theme"); } catch (e) {}
  root.dataset.theme = stored || (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");
  addEventListener("DOMContentLoaded", function () {
    document.getElementById("theme").addEventListener("click", function () {
      var next = root.dataset.theme === "dark" ? "light" : "dark";
      root.dataset.theme = next;
      try { localStorage.setItem("nonet-theme", next); } catch (e) {}
    });
  });
})();
