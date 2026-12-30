// Runs in every page before its own scripts. Mini apps look for
// `TelegramWebviewProxy` and answer to `Telegram.WebView.receiveEvent`.
// Nothing is asked here: the page could answer for the user.
(() => {
  if (window !== window.top) return;
  // The page may put its own functions in place of these later.
  const post = chrome.webview.postMessage.bind(chrome.webview);
  const write = JSON.stringify;
  const word = String;

  // Tells that the user has touched the page. The page cannot make an event
  // that is trusted, and it does not know the secret.
  const secret = '%SECRET%';
  const touched = (event) => { if (event.isTrusted) post(secret); };
  addEventListener('pointerdown', touched, true);
  addEventListener('keydown', touched, true);

  Object.defineProperty(window, 'TelegramWebviewProxy', { value: Object.freeze({
    postEvent(type, data) { post(write([word(type), data ? word(data) : ''])); },
  }) });
})();
