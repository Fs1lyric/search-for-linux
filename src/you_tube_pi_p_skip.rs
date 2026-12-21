//! Port of YouTubePiPSkip.swift: the floating video's Skip Ad, for the
//! YouTube video that's out (Settings' `float.youtubeSkipAd`).
//!
//! Float hides the page with visibility, so the player's layout and enabled
//! state say whether YouTube's own Skip button would be there to press.
//! Upstream arms an access key on it and presses that key into the page,
//! since YouTube can ignore HTMLElement.click(); GTK has no way to hand a
//! made-up key to a page (PageHands is dropped), so here the button found is
//! clicked from Search's world, and the access-key half is kept for parity.

pub const KEY: &str = "float.youtubeSkipAd";
pub const ACCESS_KEY: &str = "9";

pub fn enabled() -> bool {
    crate::prefs::with(|p| p.float_you_tube_skip_ad())
}

pub fn is_you_tube(url: Option<&str>) -> bool {
    url.and_then(|u| url::Url::parse(u).ok())
        .and_then(|u| u.host_str().map(str::to_lowercase))
        .is_some_and(|h| crate::you_tube_ads::hosts_this_run().contains(&h))
}

const FIND_BUTTON: &str = r#"function findButton(video) {
  var player = video && video.closest('.html5-video-player.ad-showing');
  if (!player) return null;
  var buttons = player.querySelectorAll('button.ytp-skip-ad-button, button.ytp-ad-skip-button-modern, button.ytp-ad-skip-button');
  for (var button of buttons) {
    if (button.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled')) continue;
    var rect = button.getBoundingClientRect();
    if (!rect.width || !rect.height) continue;
    if (getComputedStyle(button).pointerEvents === 'none') continue;
    var hidden = false;
    for (var node = button; node && node !== player; node = node.parentElement) {
      if (getComputedStyle(node).opacity === '0' || node.style?.visibility === 'hidden') {
        hidden = true;
        break;
      }
    }
    if (!hidden) return button;
  }
  return null;
}
"#;

const ARM_ACCESS_KEY: &str = r#"function armAccessKey(button) {
  var key = '9';
  if (document.querySelector('[accesskey="' + key + '"]')) return false;

  var previous = button.getAttribute('accesskey');
  button.setAttribute('accesskey', key);
  var label = button.accessKeyLabel;
  function restore() {
    clearTimeout(timeout);
    button.removeEventListener('click', accepted, true);
    if (button.getAttribute('accesskey') !== key) return;
    if (previous === null) button.removeAttribute('accesskey');
    else button.setAttribute('accesskey', previous);
  }
  function accepted(event) {
    if (event.isTrusted) restore();
  }
  button.addEventListener('click', accepted, true);
  var timeout = setTimeout(restore, 500);
  if (!label || !label.includes('⌃')) { restore(); return false; }
  return label.includes('⌥') ? 'control-option' : 'control';
}
"#;

/// Whether the floated player's Skip button is there (`arm` false), or that
/// button armed with the access key and the modifiers it answers to.
pub fn floating(hosts: &[String], arm: bool) -> String {
    format!(
        "(function () {{\n  if (!{}.includes(location.hostname)) return false;\n  {FIND_BUTTON}\n  {}\n  var button = findButton(document.querySelector('video[data-office-float]'));\n  if (!button) return false;\n  {}\n}})()",
        crate::you_tube_ads::host_list(hosts),
        if arm { ARM_ACCESS_KEY } else { "" },
        if arm { "return armAccessKey(button);" } else { "return true;" },
    )
}

/// The floated player's Skip button pressed, if it is there.
pub fn press(hosts: &[String]) -> String {
    format!(
        "(function () {{\n  if (!{}.includes(location.hostname)) return false;\n  {FIND_BUTTON}\n  var button = findButton(document.querySelector('video[data-office-float]'));\n  if (!button) return false;\n  button.click();\n  return true;\n}})()",
        crate::you_tube_ads::host_list(hosts),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use webkit6::javascriptcore;

    const HARNESS: &str = r#"var window = this;
var location = { hostname: 'www.youtube.com' };
var ad = true, disabled = false, laidOut = true, occupied = false;
var visibility = 'visible', opacity = '1';
var key = null, label = '⌃⌥9', listener = null, timeout = null;
var player = { querySelectorAll: function () { return [button]; } };
var button = {
  parentElement: player,
  closest: function () { return disabled ? this : null; },
  getBoundingClientRect: function () { return { width: laidOut ? 80 : 0, height: 30 }; },
  get accessKeyLabel() { return label; },
  getAttribute: function () { return key; },
  setAttribute: function (_, value) { key = value; },
  removeAttribute: function () { key = null; },
  addEventListener: function (_, callback) { listener = callback; },
  removeEventListener: function () { listener = null; }
};
var floated = true;
var video = {
  closest: function () { return ad ? player : null; }
};
var document = {
  querySelector: function (selector) {
    if (selector === 'video[data-office-float]') return floated ? video : null;
    return occupied || key === '9' ? button : null;
  }
};
function getComputedStyle() { return { visibility: visibility, opacity: opacity, pointerEvents: 'auto' }; }
function setTimeout(callback) { timeout = callback; return 1; }
function clearTimeout() { timeout = null; }
"#;

    fn context() -> javascriptcore::Context {
        let c = javascriptcore::Context::new();
        c.evaluate(HARNESS);
        assert!(c.exception().is_none());
        c
    }

    fn run(c: &javascriptcore::Context, js: &str) -> String {
        let v = c.evaluate(js).map(|v| v.to_str().to_string()).unwrap_or_default();
        assert!(c.exception().is_none(), "{js}: {:?}", c.exception().map(|e| e.message()));
        v
    }

    fn hosts() -> Vec<String> {
        vec!["www.youtube.com".to_string()]
    }

    #[test]
    fn floating_window_offers_only_the_floated_players_enabled_skip_button() {
        let c = context();
        let available = floating(&hosts(), false);
        let arm = floating(&hosts(), true);
        run(&c, "visibility = 'hidden'"); // Float's own stylesheet
        assert_eq!(run(&c, &available), "true");
        assert_eq!(run(&c, "key === null"), "true");
        for condition in [
            "ad = false",
            "disabled = true",
            "laidOut = false",
            "opacity = '0'",
            "floated = false",
            "occupied = true",
            "location.hostname = 'accounts.youtube.com'",
        ] {
            run(&c, &format!("ad = true; disabled = false; laidOut = true; opacity = '1'; floated = true; occupied = false; {condition}"));
            assert_eq!(run(&c, &arm), "false", "{condition}");
        }
        assert_eq!(run(&c, "key === null"), "true");
    }

    #[test]
    fn access_key_is_temporary_and_only_trusted_activation_clears_it_early() {
        let c = context();
        let arm = floating(&hosts(), true);
        run(&c, "key = 'x'");
        assert_eq!(run(&c, &arm), "control-option");
        run(&c, "listener({isTrusted: false})");
        assert_eq!(run(&c, "key"), ACCESS_KEY);
        run(&c, "listener({isTrusted: true})");
        assert_eq!(run(&c, "key === 'x' && listener === null && timeout === null"), "true");
        run(&c, "key = null; label = '⌃9'");
        assert_eq!(run(&c, &arm), "control");
        run(&c, "timeout()");
        assert_eq!(run(&c, "key === null && listener === null"), "true");
    }

    #[test]
    fn unrecognized_access_key_modifiers_leave_the_button_alone() {
        let c = context();
        run(&c, "label = ''; key = 'x'");
        assert_eq!(run(&c, &floating(&hosts(), true)), "false");
        assert_eq!(run(&c, "key === 'x' && listener === null && timeout === null"), "true");
    }

    #[test]
    fn press_clicks_only_a_skip_button_that_is_there() {
        let c = context();
        run(&c, "var clicked = 0; button.click = function () { clicked++; };");
        assert_eq!(run(&c, &press(&hosts())), "true");
        assert_eq!(run(&c, "clicked"), "1");
        run(&c, "ad = false");
        assert_eq!(run(&c, &press(&hosts())), "false");
        assert_eq!(run(&c, "clicked"), "1");
    }
}
