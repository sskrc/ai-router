/*
 * The page that holds a chat simulation's frame (simulation-host.html).
 *
 * It speaks to the app as the preview frames do (`preview-frame:ready`, then
 * `preview-frame:load` with the document) and hands the document on to
 * simulation-frame.html (beside this file), which it frames itself in a sandbox. It runs
 * nothing of the model's. The policy it is served under (frame-src 'self')
 * is what keeps the model's page from sending its frame to another address.
 *
 * Only the page that framed this one, from the app's own origin, can hand it
 * a document. What the model's page says about itself under `simulation:`
 * types goes up to the app; nothing else does.
 */
(function () {
  var frame = document.createElement('iframe');
  frame.setAttribute('sandbox', 'allow-scripts');
  frame.setAttribute('title', 'simulation');
  frame.setAttribute('src', 'simulation-frame.html');
  var ready = false;
  var held = null;

  function deliver() {
    if (ready && held !== null) {
      frame.contentWindow.postMessage({ type: 'preview-frame:load', html: held }, '*');
      held = null;
    }
  }

  window.addEventListener('message', function (event) {
    if (event.source === frame.contentWindow) {
      var said = event.data;
      if (said && said.type === 'preview-frame:ready') {
        ready = true;
        deliver();
        window.parent.postMessage({ type: 'preview-frame:ready' }, '*');
      } else if (said && typeof said.type === 'string' && said.type.indexOf('simulation:') === 0) {
        window.parent.postMessage(said, '*');
      }
      return;
    }
    if (event.source !== window.parent || event.origin !== window.location.origin) return;
    var data = event.data;
    if (!data || data.type !== 'preview-frame:load' || typeof data.html !== 'string') return;
    held = data.html;
    deliver();
  });

  document.addEventListener('DOMContentLoaded', function () {
    document.body.appendChild(frame);
  });
})();
