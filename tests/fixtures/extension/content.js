// Asks the background page and writes its answer on the page, where a test
// run reads it (the page's world sees the same DOM).
chrome.runtime.sendMessage({ hello: true }, (answer) => {
  const said = chrome.runtime.lastError
    ? "error:" + chrome.runtime.lastError.message
    : answer && answer.ok
      ? "ok visits=" + answer.visits + " tab=" + answer.tab
      : "bad:" + JSON.stringify(answer);
  document.documentElement.dataset.searchExtension = said;
});
