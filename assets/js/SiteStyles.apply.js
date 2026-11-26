function (css) {
  var sheet = document.getElementById('{{element}}');
  if (!sheet) {
    if (!css) return;
    sheet = document.createElement('style');
    sheet.id = '{{element}}';
  }
  sheet.textContent = css;
  var last = function () { document.documentElement.appendChild(sheet); };
  last();
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', last, { once: true });
}
