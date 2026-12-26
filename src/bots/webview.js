// Runs in every page before its own scripts. Mini apps look for
// `TelegramWebviewProxy` and answer to `Telegram.WebView.receiveEvent`.
(() => {
  if (window !== window.top) return;
  const send = (type, data) => chrome.webview.postMessage(JSON.stringify([String(type), data ? String(data) : '']));
  const receive = (type, data) => window.Telegram?.WebView?.receiveEvent?.(type, data);

  // A small box over the page
  const ask = (params, done) => {
    const host = document.createElement('div');
    const root = host.attachShadow({ mode: 'closed' });
    root.innerHTML = `<style>
      .back { position: fixed; inset: 0; z-index: 2147483647; background: #0008; display: flex;
        align-items: center; justify-content: center; font: 14px/20px "Segoe UI", sans-serif; }
      .box { width: min(320px, 86vw); background: #30302e; color: #faf9f5; border-radius: 8px; padding: 18px 22px 12px; }
      b { display: block; font-size: 16px; margin-bottom: 8px; }
      p { margin: 0 0 14px; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 50vh; overflow: auto; }
      .row { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 6px; }
      button { font: 600 14px "Segoe UI", sans-serif; color: #e08a6b; background: none; border: 0; border-radius: 6px;
        padding: 9px 12px; cursor: pointer; }
      button:hover { background: #ffffff14; }
      button.destructive { color: #f0716a; }
    </style><div class="back"><div class="box"><b></b><p></p><div class="row"></div></div></div>`;
    const close = (id) => { host.remove(); done(id); };
    const title = root.querySelector('b');
    title.textContent = params.title || '';
    if (!params.title) title.remove();
    root.querySelector('p').textContent = params.message || '';
    const names = { ok: 'OK', close: 'Закрыть', cancel: 'Отмена' };
    for (const button of params.buttons || [{ type: 'close', id: '' }]) {
      const made = document.createElement('button');
      made.textContent = names[button.type] || button.text || 'OK';
      if (button.type === 'destructive') made.className = 'destructive';
      made.onclick = () => close(button.id || '');
      root.querySelector('.row').append(made);
    }
    root.querySelector('.back').onclick = (event) => { if (event.target.className === 'back') close(null); };
    (document.body || document.documentElement).append(host);
  };

  const size = () => receive('viewport_changed', { height: innerHeight, is_state_stable: true, is_expanded: true });
  addEventListener('resize', size);

  Object.defineProperty(window, 'TelegramWebviewProxy', { value: Object.freeze({
    postEvent(type, data) {
      if (type === 'web_app_request_viewport') return size();
      if (type === 'web_app_open_popup') {
        let params = {};
        try { params = JSON.parse(data) || {}; } catch {}
        return ask(params, (id) => receive('popup_closed', id === null ? {} : { button_id: id }));
      }
      if (type === 'rustgram_confirm_close') {
        const buttons = [{ type: 'cancel', id: 'no' }, { type: 'destructive', id: 'yes', text: 'Закрыть' }];
        return ask({ message: 'Закрыть мини-приложение? Изменения могут не сохраниться.', buttons },
          (id) => { if (id === 'yes') send('web_app_close'); });
      }
      send(type, data);
    },
  }) });
})();
