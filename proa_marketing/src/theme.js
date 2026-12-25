// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

(function () {
  const preference = window.matchMedia("(prefers-color-scheme: dark)");

  function applyTheme() {
    let saved;
    try {
      saved = localStorage.getItem("theme");
    } catch {
      // The system preference still applies when storage is unavailable.
    }
    const dark = saved === "dark" || (saved !== "light" && preference.matches);
    document.documentElement.classList.toggle("dark", dark);
  }

  applyTheme();
  preference.addEventListener("change", applyTheme);
  window.addEventListener("storage", event => {
    if (event.key === "theme" || event.key === null) applyTheme();
  });
})();
