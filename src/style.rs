//! The look: Design.swift's colours and measures as one GTK stylesheet per
//! appearance, swapped when the look changes (Look.apply).

use crate::design::{self, Look};
use crate::prefs;
use gtk::prelude::*;
use std::cell::RefCell;

const SHEET: &str = r#"
/* Upstream draws every label in the Mac's own interface face, at the sizes
   Design.swift gives in points (.font(.system(size:))). A point there is a
   CSS pixel here, so the sizes below are upstream's own; what they need is
   a face to be drawn in. Left to GTK the window would wear whatever the
   desktop is set to — a mono face on a tiled rice, a 15px body on another
   machine — and nothing would sit where it was measured to.

   San Francisco is not on a Linux machine, so the stack names it first for
   whoever has it, then Inter, which it was drawn against, then the
   desktop's own sans. 13px is SwiftUI's own body size, the one upstream
   leaves unsaid. */
window.search,
window.search * {
  font-family: "SF Pro Text", "SF Pro Display", "Inter Variable", Inter, "Helvetica Neue", sans-serif;
}
/* Inter stands in for San Francisco, which it sets wider and darker at
   these sizes: the variable face (its text cut chosen by size), its stems
   eased toward SF Text's regular, and SF's own tracking at each size
   (Apple's table: 13 → −0.08, 12 → 0), which SwiftUI applies by itself.
   The easing only on the column's regular text: a variation set on every
   label would flatten the medium and semibold ones too. */
.tab-title, .address-line label { font-variation-settings: "wght" 370; }
window.search { font-size: 13px; letter-spacing: -0.08px; }
.tab-title, .group-name { letter-spacing: -0.04px; }
.address-line { letter-spacing: 0; }
window.search { background: @search_frame; color: @search_ink; }
window.search.launcher { background: transparent; }
.link-chooser { padding: 6px; background: @search_ground; border-radius: 14px; box-shadow: 0 8px 24px alpha(black, 0.16), inset 0 0 0 1px @search_hairline; }
.link-chooser-heading { padding: 8px 12px 6px 12px; }
.link-chooser-title { font-size: 13px; font-weight: 600; color: @search_ink; }
.link-chooser-address, .link-chooser-always { font-size: 12px; color: @search_muted; }
.link-chooser-always { color: @search_ink; }
.link-chooser-gone { font-size: 12px; color: alpha(red, 0.8); }
.link-chooser-row { padding: 4px 12px; border-radius: 9px; }
.link-chooser-row.hovering { background: @search_hover; }
.link-chooser-row.marked { background: @search_wash; }
.link-chooser-dot { min-width: 26px; min-height: 26px; border-radius: 8px; -gtk-icon-size: 12px; color: @search_muted; }
.link-chooser-name { font-size: 13px; color: @search_ink; }
.link-chooser-digit { font-size: 12px; color: @search_muted; }
.link-chooser-foot { padding: 9px 12px 6px 12px; margin-top: 6px; border-top: 1px solid @search_hairline; }
.link-chooser-keys { font-size: 10.5px; color: @search_muted; }
window.search.edge { background: @search_ground; }
.side { background: transparent; padding: 0 10px 0 10px; }
.side-band { min-height: 52px; }
.side-foot { padding: 6px 0 10px 0; }
/* AddressLine.swift: the address in Palette.muted (faint when there is
   none) on greys.hover, and the site card's button a plain 22 box, the
   line's own padding 4 after it. */
.address-line { background: @greys_frame_hover; border-radius: 9px; padding: 0 10px; font-size: 12px; color: @search_muted; }
.address-line.empty { color: @search_faint; }
.address-line.carded { padding-right: 4px; }
.address-card { min-width: 22px; min-height: 22px; padding: 0; margin: 0; border-radius: 6px; background: none; box-shadow: none; color: @search_muted; }
.address-card:hover { background: alpha(@search_ink, 0.06); }
.unread-badge { background: rgb(237,61,54); color: white; border-radius: 99px; padding: 0 2px; box-shadow: 0 0 0 1.5px @greys_frame_hover; }
.tab-shortcut-number { font-size: 11px; font-weight: 500; font-feature-settings: "tnum"; color: alpha(@search_ink, 0.65); }
.tab-lift { background: @search_ground; border: 1px solid @search_hairline; border-radius: 9px; padding: 0 9px; font-size: 12px; color: @search_ink; box-shadow: 0 4px 12px alpha(black, 0.18); }
.tab-switcher-shade { background: alpha(black, 0.12); }
/* The panel is the grid's holder, not the grid: the picked card's
   rectangle lies between the two, so a background on the grid would cover
   it. Upstream's own: ground, radius 12, 12 of padding, a hairline round
   it, and nothing see-through (TabSwitcher.grid). */
.tab-switcher-panel { padding: 12px; border-radius: 12px; background: @search_ground; box-shadow: inset 0 0 0 1px @search_hairline; }
.tab-card { padding: 8px; border-radius: 12px; }
/* The picked card wears nothing of its own: the faint rectangle behind the
   grid is the pick, and it slides (TabSwitcher.grid). */
.tab-card-chosen { background: @search_faint; border-radius: 8px; }
.tab-card-picture { border-radius: 7px; background: @greys_frame_hover; }
.tab-card-title { font-size: 12px; color: @search_ink; }
.fold-column { background: @search_frame; padding-right: 0; box-shadow: 4px 0 18px alpha(black, 0.12); }
.fold-edge { background: transparent; }
.door { min-width: 26px; min-height: 26px; padding: 0; border-radius: 7px; background: none; border: none; box-shadow: none; color: @greys_frame_muted; -gtk-icon-size: 14px; }
.tab-held { transform: scale(0.97); }
.door:hover { background: @greys_frame_hover; color: @search_ink; }
.door:active { background: @greys_frame_wash; }
.pins { padding: 0 0 2px 0; margin-bottom: 8px; }
.pin { min-width: 34px; min-height: 34px; padding: 0; border-radius: 9px; background: @greys_frame_tile; border: none; box-shadow: none; }
.pin:hover { background: @greys_frame_hover; }
.pin.live { background: @greys_frame_pin_live; }
.pin-letter { font-size: 12px; font-weight: 500; color: @greys_frame_muted; }
/* The square while its letter is typed (Side.PinField). */
.pin-field { font-size: 12px; font-weight: 500; color: @search_ink; background: none; padding: 0; min-height: 0; }
/* The bookmarks button's card and dropdown (Bookmarks.swift). */
.bookmark-card-heading { font-size: 13px; font-weight: 600; color: @search_ink; }
.bookmark-card-label { font-size: 11.5px; color: @greys_frame_muted; }
.bookmark-remove { color: alpha(#ff5f56, 0.85); }
.bookmark-row, .bookmark-foot { font-size: 12.5px; padding: 2px 8px; }
.bookmark-dropdown .muted, .bookmark-pop .muted { font-size: 12.5px; color: @greys_frame_muted; }
/* Extensions: a pinned action's badge, and its popup with no padding. */
.extension-badge { font-size: 8.5px; font-weight: 700; color: white; background: #d93025; border-radius: 4px; padding: 0 3px; min-height: 10px; }
.extension-popup > contents { padding: 0; }
.extensions-pop button.flat { padding: 3px 6px; font-size: 12.5px; }

/* Arc's Clear line above the tabs that come and go (Side.KeepLine). */
.keep-line separator { background: @search_hairline; min-height: 1px; }
.keep-clear { font-size: 11px; color: @greys_frame_muted; }
.keep-clear .keep-arrow { font-size: 8px; font-weight: 600; }
.pin.live .pin-letter { color: @search_ink; }
.tab-row { padding: 0 7px 0 10px; border-radius: 9px; }
.tab-row:hover { background: @greys_frame_hover; }
.tab-row.live { background: @greys_frame_wash; }
.tab-row.dim { opacity: 0.45; }
.tab-row.picked { box-shadow: inset 0 0 0 1px alpha(@search_ink, 0.35); }
.group-heading { padding: 0 10px; border-radius: 9px; color: @search_muted; }
.group-heading:hover { background: @greys_frame_hover; }
.group-heading.high-contrast { color: @search_ink; }
.group-heading .group-name { font-size: 12.5px; font-weight: 500; }
.group-heading .group-chevron { -gtk-icon-size: 9px; }
.tab-title { font-size: 12.5px; color: @greys_frame_muted; }
.tab-row:hover .tab-title { color: alpha(@search_ink, 0.7); }
.tab-row.live .tab-title { color: @search_ink; }
.new-tab .tab-title, .new-tab .plus { color: @greys_frame_faint; }
.new-tab:hover .tab-title, .new-tab:hover .plus { color: @greys_frame_muted; }
.plus { font-size: 14px; }
.tab-close { min-width: 15px; min-height: 15px; padding: 0; border-radius: 4px; background: none; border: none; box-shadow: none; color: @greys_frame_muted; -gtk-icon-size: 10px; opacity: 0; }
.tab-row:hover .tab-close { opacity: 1; }
.tab-close:hover { background: @greys_frame_wash; color: @search_ink; }
.mark-letter { border-radius: 3px; background: alpha(@search_ink, 0.06); color: @greys_frame_muted; }
.mark-icon { border-radius: 3px; }
.stage { background: transparent; }
.card { background: @search_ground; }
.card.on { border-radius: 10px; box-shadow: 0 1px 6px alpha(black, 0.07), 0 0 0 1px alpha(@search_ink, 0.08); }
.blank { background: @search_ground; }
.loading-line, .loading-line trough, .loading-line progress { min-height: 2px; background: none; border: none; box-shadow: none; padding: 0; }
.loading-line progress { background: @search_muted; border-radius: 0; }
.failure { padding: 40px; }
.mark-symbol { color: alpha(@search_ink, 0.75); }
.failure-ground { background: @search_ground; }
.split-hint-edge { border-radius: 10px; background: alpha(@search_ground, 0.35); box-shadow: inset 0 0 0 1px alpha(@search_ink, 0.18); color: alpha(@search_ink, 0.4); }
.stage:drop(active) { box-shadow: none; }
.split-preview { padding: 10px; background: alpha(@search_ground, 0.12); }
.split-half { background: alpha(@search_ground, 0.42); }
.split-half.proposed { background: alpha(@search_ink, 0.06); }
.split-half-edge { margin: 6px; border-radius: 10px; box-shadow: inset 0 0 0 1px alpha(@search_ink, 0.12); font-size: 13px; color: alpha(@search_ink, 0.48); }
.split-half.proposed .split-half-edge { box-shadow: inset 0 0 0 1px alpha(@search_ink, 0.3); font-weight: 500; color: alpha(@search_ink, 0.78); }
.failure-head { font-size: 15px; font-weight: 500; color: @search_ink; }
.failure-text { font-size: 13px; color: @search_muted; }
.plain-button { padding: 6px 14px; border-radius: 999px; background: @search_ink; color: @search_ground; border: none; box-shadow: none; font-size: 13px; }
.omnibox .field { padding: 14px 22px; min-height: 22px; border-radius: 14px; background: @search_ground; box-shadow: 0 8px 24px alpha(black, 0.06), inset 0 0 0 1px @search_hairline; }
.omnibox .field.refused { box-shadow: 0 8px 24px alpha(black, 0.06), inset 0 0 0 1px alpha(red, 0.35); }
.field-entry { background: none; border: none; box-shadow: none; outline: none; padding: 0; min-height: 22px; font-size: 15.5px; color: @search_ink; caret-color: @search_ink; }
.field-entry > text > placeholder { color: @search_faint; }
.field-entry > text > selection { background: alpha(@search_ink, 0.12); color: @search_ink; }
.offers { padding: 6px; border-radius: 14px; background: @search_ground; box-shadow: 0 6px 20px alpha(black, 0.07), inset 0 0 0 1px @search_hairline; }
.offer-list { background: none; }
.offer { padding: 9px 12px; border-radius: 9px; background: none; }
.offer:hover { background: @search_hover; }
.offer.picked { background: @search_wash; }
.site-chip { padding: 0 8px; min-height: 22px; border-radius: 7px; background: @search_wash; }
.site-chip-name { font-size: 13px; font-weight: 500; color: @search_ink; }
.site-offer { padding: 9px 12px; border-radius: 9px; }
.site-offer:hover { background: @search_hover; }
.offer-key { font-size: 11px; font-weight: 500; color: @search_muted; padding: 0 6px; min-height: 18px; border-radius: 5px; box-shadow: inset 0 0 0 1px @search_hairline; }
.settings { background: @search_ground; }
.settings-rail { background: alpha(@search_wash, 0.45); }
.settings-nav { padding: 8px; background: none; }
.settings-page { font-size: 13px; color: @search_muted; padding: 0 10px; min-height: 30px; border-radius: 8px; background: none; border: none; box-shadow: none; }
.settings-page .settings-page-icon { -gtk-icon-size: 16px; }
.settings-page:hover { background: @search_hover; color: @search_ink; }
.settings-page.on { background: none; color: @search_ink; }
.settings-page.on .settings-page-title { font-weight: 500; }
.settings-rail-title { font-size: 13px; font-weight: 600; color: @search_ink; margin: 14px 10px 10px 10px; }
.setting-picture { padding: 0; border: none; box-shadow: none; background: none; font-size: 11.5px; color: @search_muted; }
.setting-picture.picked { color: @search_ink; font-weight: 500; }
.miniature { background: @search_wash; border-radius: 7px; margin: 3px; box-shadow: inset 0 0 0 1px @search_hairline; }
.picked .miniature { outline: 2px solid @search_ink; outline-offset: 1px; }
.miniature .paper { background: @search_ground; border-radius: 3px; }
.miniature .tab-mark { background: alpha(@search_ink, 0.22); border-radius: 2px; }
.miniature .lit-tab { background: alpha(@search_ink, 0.55); border-radius: 2px; }
.miniature .text-line { background: alpha(@search_ink, 0.13); border-radius: 2px; }
.settings-find { min-height: 28px; font-size: 12.5px; }
.settings-count { font-size: 10.5px; font-weight: 500; font-feature-settings: "tnum"; color: @search_ink; background: @search_ground; border-radius: 9px; padding: 0 6px; min-height: 17px; }
.settings-found-head { font-size: 10.5px; font-weight: 600; letter-spacing: 0.4px; color: @search_muted; background: none; border: none; box-shadow: none; padding: 0 2px; min-height: 0; }
.settings-found-arrow { font-size: 9px; opacity: 0.6; }
.settings-more { background: none; border: none; box-shadow: none; padding: 0; min-height: 0; min-width: 0; color: alpha(@search_muted, 0.8); -gtk-icon-size: 11px; }
.settings-more.open { background: @search_hover; border-radius: 50%; color: @search_ink; }
.settings .plate-line { transition: background-color 140ms ease-out; }
.settings .plate-line.lit { background: @search_hover; }
/* The white behind the chosen row, which slides rather than switching
   rows (PageRow's chosen background: ground, radius 8, a 3px shadow). */
.settings-chosen { background: @search_ground; border-radius: 8px; box-shadow: 0 1px 3px rgba(0,0,0,0.06); }
.password-site { padding: 10px 14px; }
.password-site:hover { background: @search_hover; }
.password-site.open { background: alpha(@search_wash, 0.6); }
.password-host { font-size: 13px; color: @search_ink; }
.password-account { padding: 7px 10px; border-radius: 8px; }
.password-account:hover { background: @search_hover; }
.password-user { font-size: 12px; color: @search_ink; }
.password-user.faint { color: alpha(@search_muted, 0.7); }
.password-secret { font-family: monospace; font-size: 10px; color: @search_muted; }
.password-secret.clear { font-size: 12.5px; color: @search_ink; }
.password-field { font-size: 12.5px; border-radius: 9px; background: @search_wash; box-shadow: none; border: none; min-height: 28px; }
.bookmark-row { padding: 5px 6px; border-radius: 7px; }
.bookmark-row:hover { background: @search_hover; }
.bookmark-name { font-size: 12.5px; color: @search_ink; }
.bookmark-name.unnamed { color: @search_muted; }
.bookmark-path { font-size: 11px; color: @search_muted; }
.bookmark-count, .bookmark-empty { font-size: 11px; color: alpha(@search_muted, 0.7); }
.bookmark-arrow { color: alpha(@search_muted, 0.7); }
/* The bookmarks bar above the page (BookmarksBar), and the same bar at the
   top of the column (SideBookmarks). The bar's own ground is the window's,
   with the card's edge for a line; hover is what upstream's `hovering`
   state draws. */
.bookmarks-bar { background: @search_frame; border-bottom: 1px solid @search_hairline; }
.bookmarks-bar-item { border-radius: 6px; }
.bookmarks-bar-item:hover { background: @search_hover; }
.bookmarks-bar-name { font-size: 12px; color: @search_ink; }
.bookmarks-bar-chevron { color: alpha(@search_faint, 0.9); }
.bookmarks-bar-more { min-width: 22px; min-height: 22px; padding: 0; border-radius: 6px; background: none; border: none; box-shadow: none; }
.bookmarks-bar-chevrons { font-size: 12px; font-weight: 600; color: @search_muted; }
.bookmarks-bar-more:hover { background: @search_hover; }
.side-bookmark { border-radius: 9px; color: alpha(@search_ink, 0.75); }
.side-bookmark:hover { background: @search_hover; color: @search_ink; }
.side-bookmark-name { font-size: 12.5px; }
.side-bookmarks-line { background: @search_hairline; }
.offer-mark { font-size: 10px; font-weight: 500; border-radius: 3px; background: alpha(@search_ink, 0.06); color: @search_muted; }
.offer-glass { color: @search_muted; -gtk-icon-size: 12px; }
.offer-title { font-size: 13px; color: @search_ink; }
.offer-address { font-size: 12px; color: @search_muted; }
.offer-tag { font-size: 11px; font-weight: 500; color: @search_muted; padding: 0 6px; border-radius: 5px; box-shadow: inset 0 0 0 1px @search_hairline; }
.grip { min-width: 9px; background: none; }
paned.search-paned > separator { min-width: 0; background: none; border: none; box-shadow: none; }
popover.menu contents { border-radius: 10px; }
/* Lights.swift: macOS 26's traffic lights, 14 across, a hairline of their
   own darker colour round each; resting grey with the window behind
   (Palette.NS.resting) unless the pointer is on them. */
.lights .light { min-width: 14px; min-height: 14px; padding: 0; margin: 0; border-radius: 999px; border: none; outline: none; box-shadow: inset 0 0 0 0.5px alpha(black, 0.12); }
.lights .light.close { background: rgb(255,95,87); }
.lights .light.minimize { background: rgb(254,188,46); }
.lights .light.zoom { background: rgb(40,200,64); }
.lights .light:active { filter: brightness(0.82); }
window:backdrop .lights:not(:hover) .light { background: @search_resting; box-shadow: none; }
.side.icons .side-foot { padding: 6px 0; }
.icon-tile { border-radius: 9px; }
.icon-tile:hover { background: @search_hover; }
.icon-tile.live { background: @greys_frame_pin_live; }
.icon-tile.half { background: none; }
.icon-pair { border-radius: 10px; background: @greys_frame_tile; box-shadow: inset 0 0 0 1px @search_hairline; }
.icon-pair.live { background: @greys_frame_wash; }
/* SplitTabItem: the pair's own faint ground and the outline round it, the
   fine line between the halves, and each half's grey — square where it
   meets a lit neighbour, so the greys join with no notch. */
.split-item { border-radius: 9px; background: @greys_frame_tile; box-shadow: inset 0 0 0 1px @search_hairline; }
.split-line { background: @search_hairline; min-width: 1px; min-height: 1px; }
.split-half { border-radius: 9px; padding: 0 0 0 0; }
.split-half.hovered { background: @greys_frame_hover; }
.split-half.live { background: @greys_frame_wash; }
.split-half.picked { background: @greys_frame_wash; box-shadow: inset 0 0 0 1px alpha(@search_ink, 0.35); }
.split-half.dim { opacity: 0.45; }
.split-half.live.joins-above, .split-half.hovered.joins-above { border-top-left-radius: 0; border-top-right-radius: 0; }
.split-half.live.joins-below, .split-half.hovered.joins-below { border-bottom-left-radius: 0; border-bottom-right-radius: 0; }
.split-half.live.joins-left, .split-half.hovered.joins-left { border-top-left-radius: 0; border-bottom-left-radius: 0; }
.split-half.live.joins-right, .split-half.hovered.joins-right { border-top-right-radius: 0; border-bottom-right-radius: 0; }
.split-half .tab-title { color: @search_muted; }
.split-half.live .tab-title { color: @search_ink; }
.split-half .shy-sign { -gtk-icon-size: 9px; color: @search_muted; }
/* PaneStage: the pages' stage. Each page is a card with the window's ground
   in the gutter between two; the one the keys go to wears no line (see
   PaneStage.layout), the outline is the slot's own hairline. */
.pane-stage { background: @search_ground; }
.pane-stage > .pane { background: @search_ground; }
.pane-divider { background: none; }
/* SplitView's `whose`: whose page the other one is, on the page itself. */
.pane-whose {
  font-size: 11.5px;
  color: @search_muted;
  padding: 0 10px;
  min-height: 22px;
  border-radius: 11px;
  background: @search_ground;
  box-shadow: inset 0 0 0 1px @search_hairline;
}
/* SplitView's PaneQuestionCard: what a page of the pair asked, over it alone. */
.field-cover { background: alpha(@search_ground, 0.74); }
.field-cover.hides { background: @search_ground; }
.pane-open-tabs { padding: 0 12px; }
.pane-open-tabs-head { font-size: 11.5px; color: @search_muted; padding: 0 10px 4px 10px; }
.pane-open-tab { min-height: 28px; padding: 0 10px; border-radius: 8px; font-size: 12.5px; color: alpha(@search_ink, 0.75); }
.pane-open-tab:hover { background: @search_hover; color: @search_ink; }
.pane-question-dim { background: alpha(@search_ground, 0.62); }
.pane-question {
  background: @search_ground;
  border-radius: 14px;
  padding: 18px;
  box-shadow: inset 0 0 0 1px @search_hairline, 0 6px 18px rgba(0, 0, 0, 0.14);
}
.pane-question .pane-question-host { font-size: 13px; font-weight: 600; color: @search_ink; }
.pane-question .pane-question-said { font-size: 13px; color: @search_ink; }
.pane-question button { min-height: 26px; padding: 0 14px; border-radius: 13px; font-size: 12.5px; }
.pane-question button.ask-ok { background: @search_ink; color: @search_ground; font-weight: 500; }
.pane-question button.ask-cancel { background: alpha(@search_ink, 0.07); color: @search_ink; }
.icon-tile.picked { box-shadow: inset 0 0 0 1px alpha(@search_ink, 0.35); }
.icon-tile.in-group { box-shadow: inset 2px 0 0 alpha(@search_ink, 0.18); }
.icon-tile .plus { color: @search_muted; font-size: 15px; }
.icon-tile .tile-close { min-width: 15px; min-height: 15px; padding: 0; border-radius: 999px; background: alpha(@search_ink, 0.07); color: @search_muted; -gtk-icon-size: 8px; }
.icon-tile .corner-speaker { min-width: 13px; min-height: 13px; padding: 0; margin: -3px; border-radius: 999px; background: @search_ground; box-shadow: inset 0 0 0 1px @search_hairline; color: @search_muted; -gtk-icon-size: 7px; }
.group-heading.compact { font-size: 10px; font-weight: 600; color: @search_muted; border-radius: 6px; }
.side-panel { background: @search_ground; border-radius: 10px; box-shadow: inset 0 0 0 1px @search_hairline; margin: 8px 8px 8px 0; }
.side-panel-line { padding: 8px 12px; }
.side-panel-name { font-size: 12.5px; font-weight: 600; color: @search_ink; }
.side-panel-edge { min-width: 8px; }
.side-panel-edge .edge-grip { min-width: 3px; min-height: 28px; border-radius: 999px; background: transparent; }
.side-panel-edge:hover .edge-grip { background: alpha(@search_ink, 0.2); }
.pin-ghost { background: @search_hover; border-radius: 9px; box-shadow: inset 0 0 0 1px alpha(@search_ink, 0.16); }
.row-ghost { background: @search_hover; border-radius: 9px; box-shadow: inset 0 0 0 1px alpha(@search_ink, 0.16); padding-left: 10px; color: @search_muted; }
popover.pin-preview > contents { background: none; border: none; box-shadow: none; padding: 6px; }
.pin-preview-card { background: @search_ground; border-radius: 10px; box-shadow: 0 6px 20px alpha(black, 0.12), inset 0 0 0 1px @search_hairline; }
.pin-preview-text { padding: 9px 11px; }
.pin-preview-title { font-size: 12px; font-weight: 500; color: @search_ink; }
.pin-preview-line { font-size: 11px; color: @search_muted; }
.pin-preview-line .ink { color: @search_ink; }
popover.tab-offers > contents { background: none; border: none; box-shadow: none; padding: 8px; }
.tab-address-field { background: none; border: none; box-shadow: none; outline: none; padding: 0; min-height: 16px; font-size: 12.5px; color: @search_ink; caret-color: @search_ink; }
.tab-address-field > text > selection { background: alpha(@search_ink, 0.11); color: @search_ink; }
.findbar { padding: 8px 8px 8px 16px; border-radius: 999px; background: @search_ground; box-shadow: 0 5px 18px alpha(black, 0.10), inset 0 0 0 1px @search_hairline; margin: 12px 14px 0 0; }
.findbar.narrow { padding: 8px 6px 8px 10px; }
.findbar.missed { box-shadow: 0 5px 18px alpha(black, 0.10), inset 0 0 0 1px alpha(red, 0.35); }
.findbar entry, .findbar entry:focus-within { outline: none; background: none; border: none; box-shadow: none; min-height: 22px; padding: 0; font-size: 12.5px; color: @search_ink; }
.findbar .find-status { font-size: 10px; font-weight: 500; font-feature-settings: "tnum"; color: @search_muted; }
.findbar .find-status.missed { color: alpha(red, 0.8); }
.findbar .find-step, .findbar .find-step > button { min-width: 24px; min-height: 24px; padding: 0; background: none; border: none; box-shadow: none; color: @search_muted; -gtk-icon-size: 10px; }
.findbar .find-step.on, .findbar .find-step.on > button { color: @search_ink; }
.question { padding: 9px 12px 9px 16px; border-radius: 20px; background: @search_ground; box-shadow: 0 6px 20px alpha(black, 0.12), inset 0 0 0 1px @search_hairline; }
.question-text { font-size: 12.5px; color: @search_ink; }
.question-keep { padding: 5px 11px; border-radius: 999px; background: @search_ink; color: @search_ground; border: none; box-shadow: none; font-size: 12px; min-height: 0; }
.question-quiet { padding: 0; background: none; border: none; box-shadow: none; color: @search_muted; font-size: 12px; min-height: 0; }
.question-quiet:hover { color: @search_ink; }
.door.live { background: @greys_frame_wash; color: @search_ink; }
.space-buttons .door { -gtk-icon-size: 13px; }
/* NewSpaceCard: the card for a new space, beside the last (SpaceSwipe). */
.new-space-card { padding: 16px; }
.new-space-icon { min-width: 44px; min-height: 40px; border-radius: 10px; background: none; border: none; box-shadow: none; color: @search_ink; -gtk-icon-size: 20px; }
.new-space-icon:hover { background: @search_hover; }
.new-space-head { font-size: 13px; font-weight: 600; color: @search_ink; }
.new-space-line { font-size: 11px; color: @search_muted; }
.new-space-field { min-height: 30px; border-radius: 8px; background: @search_wash; border: none; box-shadow: none; font-size: 13px; padding: 0 10px; }
.new-space-card toggletext, .new-space-card togglebutton { font-size: 11.5px; min-height: 0; padding: 4px 10px; border-radius: 8px; background: @search_wash; color: @search_muted; border: none; box-shadow: none; }
.new-space-card togglebutton:checked { background: @search_ground; color: @search_ink; box-shadow: inset 0 0 0 1px @search_hairline; }
/* The space coming in, while its rows are still the column's (the map). */
.swipe-coming { font-size: 12.5px; color: @search_muted; padding: 10px; }

/* ProfileBadge: the window's profile as a letter in a circle. */
.profile-badge { min-width: 26px; min-height: 26px; padding: 0; background: none; border: none; box-shadow: none; border-radius: 8px; }
.profile-badge:hover { background: @greys_frame_hover; }
.profile-badge .profile-letter { font-size: 10.5px; font-weight: 600; min-width: 17px; min-height: 17px; color: @greys_frame_muted; border: 1.2px solid alpha(@greys_frame_muted, 0.6); border-radius: 999px; }
.profile-badge:hover .profile-letter { color: @search_ink; border-color: alpha(@search_ink, 0.5); }
window.float { background: black; }
.float-bar { padding: 4px; border-radius: 12px; background: alpha(black, 0.55); }
.float-bar .door { color: white; }
.float-bar .door:hover { background: alpha(white, 0.15); }
.pane { }
.pane.focused { box-shadow: inset 0 0 0 2px alpha(@search_ink, 0.18); }
paned.split-paned > separator { min-width: 6px; min-height: 6px; background: @search_frame; }
.tab-bar { background: @search_ground; padding: 0 6px; box-shadow: inset 0 -1px @search_hairline; }
.strip-tab { padding: 0 7px 0 11px; border-radius: 9px; min-height: 30px; }
.strip-tab:hover { background: @greys_white_hover; }
.strip-tab.live { background: @greys_white_wash; }
.strip-tab .tab-title { color: @greys_white_muted; }
.strip-tab.live .tab-title { color: @search_ink; }
.strip-tab:hover .tab-close { opacity: 1; }
.strip-tab.compact { padding: 0; min-width: 36px; }
.strip-tab.compact .tab-close { opacity: 0; }
.strip-tab.compact.live:hover .tab-close { opacity: 1; }
.strip-tab .tab-glyph { color: alpha(@greys_white_muted, 0.7); }
.strip-tab .tab-speaker { min-width: 15px; min-height: 15px; padding: 0; border-radius: 4px; background: none; border: none; box-shadow: none; color: @greys_frame_muted; -gtk-icon-size: 10px; }
.strip-tab .tab-speaker:hover { background: @greys_frame_wash; color: @search_ink; }
/* The pill that says what is recording, and the dot it and the row wear
   (RecordingIndicator.swift). */
.recording-pill { background: @search_ground; border: 1px solid @search_hairline; border-radius: 18px; }
.recording-pill label { font-size: 12.5px; color: @search_ink; }
.strip-pin { min-width: 30px; min-height: 30px; padding: 0; border-radius: 9px; background: none; border: none; box-shadow: none; }
.strip-pin:hover { background: @greys_white_hover; }
.strip-pin.live { background: @greys_white_wash; }
.status-line { font-size: 12px; padding: 0 11px; min-height: 26px; border-radius: 999px; background: @search_ground; color: @search_ink; box-shadow: 0 2px 10px alpha(black, 0.1), inset 0 0 0 1px @search_hairline; }
.announcement { font-size: 12px; padding: 9px 15px; border-radius: 999px; background: @search_ground; color: @search_ink; box-shadow: 0 6px 18px alpha(black, 0.1), inset 0 0 0 1px @search_hairline; }
.announcement .muted { color: @search_muted; }
.pointer-lock-hint { font-size: 14px; font-weight: 500; color: white; padding: 0 18px; min-height: 36px; border-radius: 999px; background: alpha(black, 0.72); }
.popup-sign { min-width: 17px; min-height: 15px; padding: 0; border-radius: 4px; color: alpha(@search_muted, 0.75); }
.popup-sign:hover, .popup-sign:checked { color: @search_ink; background: alpha(@search_ink, 0.07); }
.popup-menu-heading { font-size: 11px; font-weight: 500; color: @search_muted; padding: 11px 16px 3px 16px; }
.popup-menu-list { padding: 6px; }
.popup-menu-item { font-size: 12.5px; color: @search_ink; padding: 6px 10px; border-radius: 8px; }
.popup-menu-item:hover { background: @search_wash; }
.pointer-lock-hint .key { font-size: 12px; font-weight: 600; padding: 0 6px; min-height: 20px; border-radius: 5px; box-shadow: inset 0 0 0 1px alpha(white, 0.6); }
.peek-shade { background: alpha(black, 0.22); }
.peek { border-radius: 12px; background: @search_ground; box-shadow: 0 10px 30px alpha(black, 0.25); }
.peek-door { background: @search_ground; border-radius: 8px; box-shadow: inset 0 0 0 1px @search_hairline; }
/* The reminder over a page in full screen (FullScreenEscape): light on
   dark whatever the look, since it lies over a video. */
.esc-reminder { padding: 0 18px; min-height: 36px; border-radius: 999px; background: alpha(black, 0.72); color: white; font-size: 14px; font-weight: 500; opacity: 1; transition: opacity 200ms ease-out; }
.esc-reminder.fading { opacity: 0; }
.esc-reminder .esc-key { margin: 0 2px; font-size: 12px; font-weight: 600; padding: 0 6px; min-height: 20px; border-radius: 5px; box-shadow: inset 0 0 0 1px alpha(white, 0.6); }
/* What plays in another tab, at the foot of the column (Player.swift). */
.player-holder { padding: 0 8px 4px 8px; }
.player-row { padding: 0 7px 0 10px; border-radius: 9px; box-shadow: inset 0 0 0 1px @search_hairline; }
.player-row:hover { background: @search_hover; }
.player-title { font-size: 12.5px; color: @search_muted; }
.player-button { min-width: 15px; min-height: 15px; padding: 0; border-radius: 999px; background: none; box-shadow: none; color: @search_muted; -gtk-icon-size: 9px; }
.player-button:hover { background: alpha(@search_ink, 0.07); }
/* A blank tab's grid of Home sites (HomeGrid.swift). */
.home-tile { border-radius: 14px; background: none; box-shadow: inset 0 0 0 1px @search_hairline; font-size: 12px; color: @search_muted; padding: 0 10px; }
.home-tile:hover { background: @search_hover; }
/* Search › About Search (About.swift). */
.about { padding: 34px 28px 20px 28px; background: @search_ground; }
.about-name { font-size: 15px; font-weight: 600; color: @search_ink; }
.about-version { font-size: 11px; color: @search_muted; margin-top: 3px; }
.about-copyright { font-size: 10.5px; color: @search_faint; }
/* Developer Mode's bar over the page's corner (DevMode.swift). */
.dev-bar { min-height: 26px; padding: 0 3px 0 9px; border-radius: 999px; background: @search_ground; box-shadow: 0 3px 12px alpha(black, 0.08), inset 0 0 0 1px @search_hairline; }
.dev-sign { color: @search_muted; -gtk-icon-size: 10px; margin-right: 4px; }
.dev-address { font-family: monospace; font-size: 11px; color: @search_ink; margin-right: 6px; }
.dev-tool { min-width: 22px; min-height: 22px; padding: 0; border-radius: 6px; background: none; box-shadow: none; color: @search_muted; -gtk-icon-size: 11px; }
.dev-tool:hover { background: @search_hover; }
.dev-tool.on { background: @search_wash; color: @search_ink; }
.toast { padding: 8px 14px; border-radius: 999px; background: @search_ink; color: @search_ground; font-size: 12.5px; margin-bottom: 18px; }
.at-rest-dim { font-size: 12.5px; color: @greys_frame_muted; }
.at-rest-site { font-size: 12.5px; font-weight: 500; color: @search_ink; }
.at-rest-name { font-size: 12.5px; color: @search_ink; }
.plate { background: @search_ground; border-radius: 16px; box-shadow: 0 12px 34px alpha(black, 0.16), inset 0 0 0 1px @search_hairline; }
.plate-title { font-size: 17px; font-weight: 600; color: @search_ink; }
.hidden-row { padding: 9px 14px; }
.hidden-row.hovering { background: @search_hover; }
.hidden-label { font-size: 13px; color: @search_ink; }
.hidden-note { font-size: 11.5px; color: @search_muted; }
.style-editor-box { background: @search_wash; border-radius: 10px; }
.style-editor, .style-editor text { background: transparent; font-size: 12px; color: @search_ink; }
.style-corner { color: @search_faint; }
.style-corner:hover { color: @search_muted; }
.plate-page-title { font-size: 22px; font-weight: 600; color: @search_ink; }
.plate-card { background: @search_ground; border-radius: 11px; box-shadow: inset 0 0 0 1px @search_hairline; }
separator.plate-rule { min-height: 1px; background: @search_hairline; }
.plate-line { padding: 11px 14px; }
.import-row { padding: 9px 14px; }
.import-row:hover { background: @search_hover; }
.plate-ink { font-size: 13px; color: @search_ink; }
.plate-detail { font-size: 11.5px; color: @search_muted; }
.plate-caption { font-size: 11.5px; font-weight: 500; color: @search_muted; }
.plate-hunt { padding: 8px 12px; border-radius: 10px; background: @search_wash; border: none; box-shadow: none; font-size: 13px; color: @search_ink; }
.plate-nothing { padding: 18px 14px; font-size: 13px; color: @search_muted; }
.plate-quick { padding: 4px 8px; min-height: 0; border-radius: 999px; background: @search_wash; border: none; box-shadow: none; font-size: 11.5px; color: @search_ink; }
.plate-pill, .plate-pill-filled { padding: 5px 10px; min-height: 0; border-radius: 999px; border: none; font-size: 11.5px; }
.plate-pill { background: @search_ground; color: @search_ink; box-shadow: inset 0 0 0 1px @search_hairline; }
.plate-pill:hover { background: @search_hover; }
.plate-pill-filled { background: @search_ink; color: @search_ground; box-shadow: none; }
.plate-muted { font-size: 12px; color: @search_muted; }
.plate-faint { font-size: 12px; color: @search_faint; }
.plate-row { padding: 9px 14px; }
.plate-row:hover { background: @search_hover; }
.plate-scrim { background: alpha(black, 0.0); }
/* The Themes page (ThemesPage.swift): the card ring around the chosen
   preview, the name under it, and a knob's label. */
.theme-thumb { border-radius: 10px; box-shadow: inset 0 0 0 1px @search_hairline; }
.theme-thumb.empty { background: @search_wash; color: @search_muted; font-size: 12px; }
.theme-card { padding: 3px; border-radius: 13px; background: transparent; box-shadow: none; }
.theme-card:hover { background: @search_hover; }
.theme-ring { padding: 3px; border-radius: 13px; }
.theme-ring.on { box-shadow: inset 0 0 0 2.5px @search_ink; }
.theme-card-name { font-size: 11.5px; color: @search_muted; }
.theme-card-name.on { font-weight: 500; color: @search_ink; }
.theme-knob { font-size: 12px; color: @search_muted; }
/* SwiftUI's segmented Picker, which GTK has as linked toggle buttons: the
   chosen segment in the ink, the rest readable rather than washed out
   (the Themes page's families, the welcome's Tabs wear and its browsers). */
.segmented button { background: @search_wash; background-image: none; box-shadow: none; border: 1px solid @search_hairline; color: @search_muted; font-size: 12px; padding: 4px 12px; min-height: 0; text-shadow: none; }
.segmented button:hover { background: @search_hover; color: @search_ink; }
.segmented button:checked { background: @search_ink; color: @search_ground; border-color: @search_ink; }
/* News by email (OptIn.swift): the field, the hint under it, the tick on
   a thank-you and the line a failure leaves. */
.optin-field, .optin-field text { background: @search_wash; color: @search_ink; font-size: 12.5px; }
.optin-field { padding: 6px 10px; border-radius: 8px; border: none; box-shadow: none; }
.optin-hint, .optin-hint label { font-size: 11.5px; color: @search_muted; }
.optin-did-you-mean { background: transparent; color: @search_ink; text-decoration: underline; }
.optin-tick { font-size: 11px; font-weight: 600; color: @search_safe; }
.optin-trouble { font-size: 11.5px; color: @search_unsafe; }
.optin-head { font-size: 13px; font-weight: 600; color: @search_ink; }
.optin-line { font-size: 12px; color: @search_muted; }
.optin-block { padding: 14px; border-radius: 11px; background: alpha(@search_wash, 0.55); }
.optin-fine, .optin-fine label { font-size: 11px; color: @search_muted; }
.dim { opacity: 0.55; }
/* The welcome (Welcome.swift): the ground over the window, the headings,
   the key rows, and the two small drawings of the window. */
.welcome { background: @search_ground; }
.welcome-name { font-size: 34px; font-weight: 500; color: @search_ink; }
.welcome-heading { font-size: 26px; font-weight: 500; color: @search_ink; }
.welcome-line { font-size: 14px; color: @search_muted; }
.welcome-default { font-size: 13px; color: @search_ink; }
.welcome-key { padding: 3px 7px; border-radius: 6px; background: @search_wash; font-size: 12px; font-weight: 500; color: @search_ink; }
.welcome-card { padding: 14px 16px; border-radius: 12px; box-shadow: inset 0 0 0 1px @search_hairline; }
.welcome-card-title { font-size: 13.5px; color: @search_ink; }
.welcome-card-line { font-size: 11.5px; color: @search_muted; }
.welcome-way { padding: 10px; border-radius: 14px; background: transparent; box-shadow: inset 0 0 0 1px @search_hairline; }
.welcome-way:hover { background: @search_hover; }
.welcome-way.on { background: @search_wash; box-shadow: inset 0 0 0 1px alpha(@search_ink, 0.35); }
.welcome-way-picture { border-radius: 8px; }
.welcome-way-name { font-size: 13px; color: @search_muted; }
.welcome-way-name.on { font-weight: 500; color: @search_ink; }
/* What's new, once after an update (WhatsNew.swift): the card over the
   window, and every version's notes. */
.news-over { background: alpha(black, 0.28); }
.news-version { font-size: 14px; font-weight: 600; color: @search_ink; }
.news-headline { font-size: 13px; color: @search_ink; }
.news-caption { font-size: 11.5px; font-weight: 500; color: @search_muted; }
.news-line { font-size: 12.5px; color: @search_ink; }
.news-dot { font-size: 12.5px; color: @search_faint; }
"#;

/// What tweens rather than snaps, and over how long.
///
/// On a Mac these come free: a row's `.animation(Motion.quick)` tweens its
/// background, its text colour and the close button's opacity the moment the
/// pointer arrives, because SwiftUI diffs the view. GTK draws whatever the
/// style says now, so each state change that upstream animates is named
/// here, and GTK's own CSS transitions carry it. The length is upstream's
/// `Motion.quick` — ease-out 0.14s — since that is the curve every row,
/// pill and button in Search moves its colours on.
///
/// Added last in `apply`, and left out altogether with Reduce animations on,
/// so nothing has to be unwound: the rule simply isn't there, and GTK snaps
/// as before.
const TWEENED: &[&str] = &[
    // Rows and pills that light under the pointer, or when they are the
    // live one (TabRow, StripTab, Pin, PlateRow, BookmarkRow).
    ".tab-row",
    ".tab-row .tab-title",
    ".tab-close",
    ".strip-tab",
    ".strip-pin",
    ".pin",
    ".plate-row",
    ".import-row",
    ".plate-pill",
    ".bookmark-row",
    ".side-bookmark",
    ".bookmarks-bar-item",
    ".bookmarks-bar-more",
    ".hidden-row",
    ".group-heading",
    ".new-tab",
    ".new-tab .tab-title",
    ".new-tab .plus",
    ".tab-speaker",
    // Panels and their rows (Passwords, Popup, Player, Offers, Settings).
    ".password-site",
    ".password-account",
    ".popup-menu-item",
    ".popup-sign",
    ".player-row",
    ".player-button",
    ".offer",
    ".site-offer",
    ".settings-page",
    ".segmented button",
    ".question-quiet",
    ".link-chooser-row",
    ".find-step",
    ".findbar",
    ".dev-tool",
    // Cards and tiles (Home, Themes, TabSwitcher, Welcome, Spaces).
    ".card",
    ".home-tile",
    ".icon-tile",
    ".icon-pair",
    ".tab-card",
    ".theme-card",
    ".theme-card-name",
    ".theme-ring",
    ".style-corner",
    ".welcome-way",
    ".welcome-way-name",
    ".new-space-icon",
    ".profile-badge",
    // The column's edges and the split's halves.
    ".door",
    ".float-bar .door",
    ".side-panel-edge",
    ".split-half",
];

/// The properties above tween on: the ones upstream's rows actually change
/// between states. Not `background` wholesale — a plain colour animates,
/// but a gradient or an image would be re-rendered every frame for nothing.
const TWEENED_PROPERTIES: &[&str] = &[
    "background-color",
    "color",
    "opacity",
    "box-shadow",
    "border-color",
    "outline-color",
];

/// The rule that carries the state changes above, or nothing at all with
/// Reduce animations on.
fn tweened_css(reduced: bool) -> String {
    if reduced {
        return String::new();
    }
    // Upstream's quick, in GTK's milliseconds. `light` leaves quick alone
    // (it is already over before a missed frame shows), so there is one
    // length here rather than two.
    let transitions = TWEENED_PROPERTIES
        .iter()
        .map(|property| format!("{property} 140ms ease-out"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "\n{} {{ transition: {transitions}; }}\n",
        TWEENED.join(",\n")
    )
}

thread_local! {
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
}

/// Whether the desktop asks for dark (the portal's colour scheme, through GTK).
pub fn system_dark() -> bool {
    std::env::var("SEARCH_SYSTEM_DARK").is_ok()
        || std::env::var("GTK_THEME").is_ok_and(|t| t.to_lowercase().contains("dark"))
        || gtk::is_initialized_main_thread()
            && gtk::gio::SettingsSchemaSource::default()
                .and_then(|src| src.lookup("org.gnome.desktop.interface", true))
                .is_some_and(|_| {
                    gtk::gio::Settings::new("org.gnome.desktop.interface").string("color-scheme")
                        == "prefer-dark"
                })
}

pub fn dark() -> bool {
    prefs::with(|p| p.look()).is_dark(system_dark())
}

/// Loads the stylesheet for the look now in force, above the user's own
/// gtk.css so the app keeps its own face.
pub fn apply() {
    use std::sync::atomic::Ordering;
    design::motion::INSTANT.store(prefs::with(|p| p.instant_motion()), Ordering::Relaxed);
    if let Some(settings) = gtk::Settings::default() {
        design::motion::REDUCED.store(!settings.is_gtk_enable_animations(), Ordering::Relaxed);
    }
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };
    let glass = prefs::with(|p| crate::glass::css(p.glass(), p.glass_clear(), p.glass_grain()));
    let css = format!(
        "{}{}{}{}{}{}{}{}{}{}",
        design::css(dark()),
        SHEET,
        glass,
        crate::accounts::CSS,
        crate::little::CSS,
        crate::space_gradient::CSS,
        crate::segmented::CSS,
        crate::switch::CSS,
        crate::space_dot::CSS,
        tweened_css(design::motion::reduced())
    );
    PROVIDER.with(|p| {
        let mut p = p.borrow_mut();
        let provider = p.get_or_insert_with(|| {
            let provider = gtk::CssProvider::new();
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_USER + 1,
            );
            provider
        });
        provider.load_from_string(&css);
    });
    // Pages follow the frame: prefers-color-scheme comes from here. What
    // the frame is drawing, not the raw setting — on System, GTK's own
    // reading of the desktop can differ from system_dark()'s, and a page
    // then called itself light inside a dark window, which left Dusk
    // (whose script asks the page) doing nothing at all.
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_interface_color_scheme(if dark() {
            gtk::InterfaceColorScheme::Dark
        } else {
            gtk::InterfaceColorScheme::Light
        });
    }
}

pub fn watch_look() {
    if let Some(settings) = gtk::Settings::default() {
        settings.connect_gtk_enable_animations_notify(|_| apply());
    }
    prefs::watch(|k| {
        // Reduce animations takes the transitions out of the sheet, so the
        // switch has to re-apply it as well as the look does.
        if k == "look" || k == design::motion::INSTANT_KEY || k == design::motion::LIGHT_KEY {
            apply();
        }
    });
    let _ = Look::ALL;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every class the transition rule names has to be a class the sheet
    /// actually styles: a typo here is a rule that matches nothing, and
    /// nothing says so at runtime — the state change just keeps snapping.
    #[test]
    fn every_tweened_selector_is_one_the_sheet_styles() {
        let sheets = format!(
            "{}{}{}{}{}",
            SHEET,
            crate::accounts::CSS,
            crate::little::CSS,
            crate::space_gradient::CSS,
            crate::segmented::CSS
        );
        for selector in TWEENED {
            for part in selector.split_whitespace() {
                if !part.starts_with('.') {
                    // A plain element, e.g. `button` in `.segmented button`.
                    continue;
                }
                assert!(sheets.contains(part), "{selector}: the sheet has no {part}");
            }
        }
    }

    #[test]
    fn the_rule_carries_the_states_on_upstreams_quick() {
        let css = tweened_css(false);
        // 0.14s, the one length every row's colours move on.
        assert!(css.contains("140ms ease-out"), "{css}");
        assert!(css.contains("background-color 140ms ease-out"), "{css}");
        assert!(css.contains("opacity 140ms ease-out"), "{css}");
        // The rows that light under the pointer are in it.
        assert!(css.contains(".tab-row"));
        assert!(css.contains(".strip-tab"));
        // It closes: one rule, one block.
        assert_eq!(css.matches('{').count(), 1);
        assert_eq!(css.matches('}').count(), 1);
    }

    #[test]
    fn reduce_animations_takes_the_rule_out_altogether() {
        assert_eq!(tweened_css(true), "");
    }
}
