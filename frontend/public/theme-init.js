// SPDX-License-Identifier: GPL-3.0-or-later

(() => {
  let preference;
  try {
    preference = localStorage.getItem("aeiou.theme");
  } catch {
    // The system appearance is still available without storage.
  }
  const systemDark = window.matchMedia?.("(prefers-color-scheme: dark)").matches;
  document.documentElement.dataset.theme =
    preference === "light" || preference === "dark" ? preference : systemDark ? "dark" : "light";
})();
