function steady(c) {
  return /^[a-zA-Z][\w-]{2,29}$/.test(c) && !/\d{3,}/.test(c) &&
         !/^(css|sc|jsx|emotion|svelte|styles?)-/.test(c);
}
function pattern(el) {
  var classes = (typeof el.className === 'string' ? el.className.trim().split(/\s+/) : [])
    .filter(steady).slice(0, 6);
  return classes.length ? el.tagName.toLowerCase() + '.' + classes.map(CSS.escape).join('.') : '';
}
