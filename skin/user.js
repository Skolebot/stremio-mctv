// For the Safari look (see chrome/userChrome.css). Firefox reads this each time it starts.
// Lets the look be used at all.
user_pref("toolkit.legacyUserProfileCustomizations.stylesheets", true);
user_pref("svg.context-properties.content.enabled", true);
// Windows' own blur behind the window. (2: acrylic, the clear one.)
user_pref("widget.windows.mica", true);
user_pref("widget.windows.mica.toplevel-backdrop", 2);
// (0: menus are drawn by the look itself, with the page blurred behind them.)
user_pref("widget.windows.mica.popups", 0);
// No underlined letters in menus.
user_pref("ui.key.menuAccessKey", 0);
// No chatbot in the menus, and no advert at the top of the one behind the three dots.
user_pref("browser.ml.chat.menu", false);
user_pref("identity.fxaccounts.toolbar.appMenuSignInPromo.dismissed", true);
user_pref("browser.tabs.inTitlebar", 1);
user_pref("browser.uidensity", 0);
user_pref("sidebar.verticalTabs", false);
// What you searched for stays in the address on the page with the results, as in Safari.
user_pref("browser.urlbar.showSearchTerms.featureGate", true);
// A calm start page: your favourites, no adverts and no news.
user_pref("browser.newtabpage.activity-stream.showSponsored", false);
user_pref("browser.newtabpage.activity-stream.showSponsoredTopSites", false);
user_pref("browser.newtabpage.activity-stream.feeds.section.topstories", false);
user_pref("browser.newtabpage.activity-stream.showWeather", false);
// (Its sign-in button isn't on Safari's bar. It's still in the menu.)
user_pref("identity.fxaccounts.toolbar.defaultVisible", false);
// Less memory: one process kept ready instead of three, one for each website, no start page kept ready,
// fewer pages kept for "back", and fewer unpacked pictures.
user_pref("dom.ipc.processPrelaunch.fission.number", 1);
user_pref("dom.ipc.processCount.webIsolated", 1);
user_pref("browser.newtab.preload", false);
user_pref("browser.sessionhistory.max_total_viewers", 3);
user_pref("image.mem.surfacecache.max_size_kb", 524288);
user_pref("browser.tabs.unloadOnLowMemory", true);
// A Mac's scrollbars: a round thumb over the page that fades away, without arrows.
user_pref("widget.non-native-theme.scrollbar.style", 1);
user_pref("ui.scrollArrowStyle", 0);
// Letters without coloured edges, and the mouse wheel rolls out softly.
user_pref("gfx.font_rendering.cleartype_params.cleartype_level", 0);
user_pref("gfx.font_rendering.cleartype_params.rendering_mode", 5);
user_pref("general.smoothScroll.msdPhysics.enabled", true);
// Finding a word: all of them are marked in pale yellow, the one you're at in strong yellow. (2, 0, 0, 0 is Firefox's way
// of saying "the letters keep their colour". With a colour of their own, Firefox turned the two round on white pages: black
// boxes with yellow letters.)
user_pref("findbar.highlightAll", true);
user_pref("ui.textHighlightBackground", "rgba(255, 214, 10, 0.42)");
user_pref("ui.textHighlightForeground", "rgba(2, 0, 0, 0)");
user_pref("ui.textSelectAttentionBackground", "rgba(255, 184, 0, 0.85)");
user_pref("ui.textSelectAttentionForeground", "rgba(2, 0, 0, 0)");
// No card with a picture under a tab you point at: Safari has the overview for that.
user_pref("browser.tabs.hoverPreview.enabled", false);
