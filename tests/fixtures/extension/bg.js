// Answers the content script: counts its visits in storage.local and says
// which tab it is, so the page can show that the whole chain worked.
chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (!message || !message.hello) return;
  chrome.storage.local.get("visits").then((kept) => {
    const visits = (kept.visits || 0) + 1;
    return chrome.storage.local.set({ visits }).then(() => {
      chrome.action.setBadgeText({ text: String(visits) });
      sendResponse({ ok: true, visits, tab: sender.tab ? sender.tab.id : -1, i18n: typeof chrome.i18n.getMessage("@@extension_id") });
    });
  });
  return true;
});
chrome.runtime.onInstalled.addListener(() => chrome.alarms.create("tick", { delayInMinutes: 1 }));
