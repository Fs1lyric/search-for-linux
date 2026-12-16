chrome.storage.local.get("visits").then((kept) => {
  document.getElementById("said").textContent = "Visits counted: " + (kept.visits || 0);
});
