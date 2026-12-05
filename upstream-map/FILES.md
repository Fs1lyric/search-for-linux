# Upstream file map

Every file in upstream `Sources/Search`, the batch that ports it, and its Swift line count.
Tick a file when its Rust module (same name, snake_case, in `src/`) is ported and its upstream tests are ported too.

## B00 Shell — 15 files, 8,466 lines

- [x] `App.swift` (2,440)
- [x] `Closing.swift` (111)
- [x] `DateOrder.swift` (21)
- [x] `Design.swift` (732)
- [x] `Dialogs.swift` (486)
- [x] `Icons.swift` (1,009)
- [-] `KeyLayout.swift` (129)
- [x] `LocalText.swift` (23)
- [x] `OneWindow.swift` (320)
- [-] `PerfLog.swift` (77)
- [x] `Prefs.swift` (1,832)
- [x] `Store.swift` (327)
- [x] `StoreRelay.swift` (193)
- [x] `WindowTitle.swift` (46)
- [x] `Windows.swift` (720)

## B01 Address + omnibox — 14 files, 4,062 lines

- [x] `Address.swift` (157)
- [x] `AddressCommands.swift` (201)
- [x] `AddressLine.swift` (157)
- [x] `EmailTypo.swift` (100)
- [x] `Engine.swift` (91)
- [x] `EngineSuggest.swift` (229)
- [x] `Fuzzy.swift` (114)
- [x] `Keyword.swift` (73)
- [x] `Launcher.swift` (817)
- [x] `Links.swift` (613)
- [x] `Omnibox.swift` (1,003)
- [x] `Registrable.swift` (25)
- [x] `SiteSearch.swift` (389)
- [-] `Substitutions.swift` (93)

## B02 Tabs core — 12 files, 18,284 lines

- [x] `Archive.swift` (308)
- [x] `AtRest.swift` (341)
- [x] `AtRestLine.swift` (141)
- [x] `Browser.swift` (10,544)
- [x] `Hidden.swift` (154)
- [x] `Session.swift` (212)
- [x] `Sleep.swift` (491)
- [x] `Stage.swift` (1,388)
- [-] `Stuck.swift` (94)
- [x] `Tab.swift` (4,065)
- [x] `Trim.swift` (61)
- [ ] `Twins.swift` (485)

## B03 Sidebar + tab bar — 29 files, 14,080 lines

- [x] `BrowserPinFolders.swift` (193)
- [x] `ColumnMenu.swift` (67)
- [x] `Curtain.swift` (685)
- [x] `Fold.swift` (1,231)
- [-] `FoldFrames.swift` (350)
- [x] `Glass.swift` (163)
- [x] `Lights.swift` (182)
- [-] `LiquidTab.swift` (291)
- [x] `MovePicked.swift` (132)
- [x] `PinDrop.swift` (141)
- [x] `PinFolderViews.swift` (267)
- [x] `PinFolders.swift` (457)
- [x] `PinIconHome.swift` (113)
- [x] `PinPreview.swift` (247)
- [x] `Pins.swift` (228)
- [x] `Plate.swift` (275)
- [x] `Side.swift` (2,961)
- [x] `SideIcons.swift` (348)
- [x] `SidePanel.swift` (952)
- [x] `StatusLine.swift` (157)
- [x] `TabBar.swift` (2,692)
- [x] `TabDrag.swift` (448)
- [x] `TabGroup.swift` (34)
- [x] `TabGroups.swift` (413)
- [x] `TabLift.swift` (114)
- [x] `TabOffers.swift` (146)
- [x] `TabShortcutHint.swift` (26)
- [x] `TabSwitcher.swift` (677)
- [x] `UnreadBadge.swift` (90)

## B04 Spaces + profiles — 8 files, 4,997 lines

- [x] `Accounts.swift` (323)
- [x] `Profiles.swift` (446)
- [x] `SpaceGradient.swift` (923)
- [x] `SpaceRoutes.swift` (277)
- [x] `SpaceSwipe.swift` (1,060)
- [x] `Spaces.swift` (1,374)
- [x] `SpacesExport.swift` (383)
- [x] `Swipe.swift` (211)

## B05 Split, panes, peek, float — 9 files, 5,638 lines

- [x] `Float.swift` (1,706)
- [x] `Little.swift` (669)
- [x] `PaneStage.swift` (1,348)
- [x] `Peek.swift` (473)
- [x] `PopoverSide.swift` (255)
- [x] `PopupGesture.swift` (206)
- [x] `Split.swift` (140)
- [x] `SplitTabItem.swift` (394)
- [x] `SplitView.swift` (447)

## B06 Page tools — 22 files, 8,601 lines

- [x] `AutoScroll.swift` (107)
- [x] `CaptureChoices.swift` (145)
- [x] `Find.swift` (155)
- [x] `ImageMenu.swift` (388)
- [x] `KeptScroll.swift` (36)
- [x] `LinkChooser.swift` (116)
- [x] `LinkChooserPanel.swift` (418)
- [x] `Markdown.swift` (1,074)
- [x] `PageDrafts.swift` (73)
- [x] `PageFind.swift` (886)
- [-] `PageHands.swift` (588)
- [-] `PageOutline.swift` (657)
- [x] `PageQuestions.swift` (180)
- [x] `Reader.swift` (622)
- [x] `Recall.swift` (661)
- [x] `Screenshots.swift` (215)
- [x] `Scrollbars.swift` (47)
- [-] `Sharing.swift` (23)
- [x] `SiteStyles.swift` (301)
- [x] `Snap.swift` (618)
- [-] `Translate.swift` (1,154)
- [x] `WheelGlide.swift` (137)

## B07 Shield + privacy — 13 files, 4,286 lines

- [x] `BlockedPopups.swift` (249)
- [x] `CleanLink.swift` (75)
- [ ] `ClientCertificates.swift` (322)
- [ ] `Notifications.swift` (503)
- [x] `PointerLock.swift` (213)
- [x] `Privacy.swift` (157)
- [x] `Proxy.swift` (395)
- [ ] `RecordingIndicator.swift` (249)
- [x] `Shield.swift` (280)
- [ ] `SiteCard.swift` (987)
- [x] `SiteLocation.swift` (228)
- [x] `Webmail.swift` (260)
- [x] `YouTubeAds.swift` (368)

## B08 Media + full screen — 10 files, 1,493 lines

- [-] `FrameRate.swift` (156)
- [x] `FullScreenEscape.swift` (422)
- [-] `FullScreenReturn.swift` (80)
- [-] `FullScreenReveal.swift` (148)
- [-] `LiveRate.swift` (59)
- [x] `MediaKeys.swift` (153)
- [-] `NativePiP.swift` (107)
- [-] `PaceFrames.swift` (162)
- [x] `Player.swift` (164)
- [x] `VideoKeys.swift` (42)

## B09 History, bookmarks, downloads — 8 files, 4,977 lines

- [x] `Bookmarks.swift` (1,874)
- [x] `BookmarksBar.swift` (404)
- [x] `BookmarksFile.swift` (164)
- [x] `DownloadsFloat.swift` (317)
- [x] `Fetching.swift` (801)
- [x] `History.swift` (912)
- [x] `LiveFolders.swift` (390)
- [x] `Loot.swift` (115)

## B10 Passwords + forms — 5 files, 3,496 lines

- [x] `Forms.swift` (1,255)
- [x] `MeCard.swift` (184)
- [-] `Passkeys.swift` (1,262)
- [x] `Passwords.swift` (286)
- [x] `Vault.swift` (509)

## B11 Import — 10 files, 5,000 lines

- [x] `Import.swift` (1,653)
- [-] `ImportArc.swift` (354)
- [x] `ImportFile.swift` (398)
- [x] `ImportGeckoTabs.swift` (98)
- [x] `ImportPanel.swift` (680)
- [x] `ImportRecord.swift` (60)
- [x] `ImportSession.swift` (347)
- [-] `ImportSidebars.swift` (641)
- [-] `ImportWebKit.swift` (317)
- [x] `ImportZen.swift` (452)

## B12 Settings + internal pages — 19 files, 10,560 lines

- [x] `About.swift` (92)
- [x] `DevMode.swift` (185)
- [x] `Dusk.swift` (772)
- [x] `DuskColours.swift` (825)
- [x] `HomeGrid.swift` (57)
- [x] `HomeStickers.swift` (444)
- [x] `HomeTheme.swift` (446)
- [x] `HomeWalls.swift` (598)
- [x] `HotKey.swift` (100)
- [x] `Inspector.swift` (400)
- [x] `InternalPages.swift` (182)
- [x] `OptIn.swift` (507)
- [x] `Settings.swift` (1,874)
- [x] `SettingsIndex.swift` (1,203)
- [x] `Shortcuts.swift` (669)
- [x] `ShortcutsPage.swift` (256)
- [x] `ThemesPage.swift` (325)
- [x] `Welcome.swift` (603)
- [x] `WhatsNew.swift` (1,022)

## B13 Extensions — 19 files, 15,792 lines

- [x] `Crx.swift` (296)
- [ ] `ExtensionCapture.swift` (498)
- [ ] `ExtensionExternal.swift` (128)
- [ ] `ExtensionFetch.swift` (953)
- [x] `ExtensionFiles.swift` (42)
- [ ] `ExtensionNative.swift` (460)
- [ ] `ExtensionOffscreen.swift` (285)
- [ ] `ExtensionPageScript.swift` (271)
- [ ] `ExtensionPopup.swift` (541)
- [x] `ExtensionRedirectPolicy.swift` (127)
- [ ] `ExtensionReturnNavigation.swift` (106)
- [x] `ExtensionSandbox.swift` (123)
- [x] `ExtensionShims.swift` (7,434)
- [ ] `ExtensionSiteAccess.swift` (336)
- [ ] `ExtensionSocket.swift` (187)
- [ ] `ExtensionWatch.swift` (313)
- [ ] `ExtensionWorkerRecovery.swift` (197)
- [ ] `Extensions.swift` (2,950)
- [ ] `ExtensionsUI.swift` (545)

## B14 AI + agent — 9 files, 4,544 lines

- [-] `AI.swift` (187)
- [-] `AIAssist.swift` (616)
- [-] `AIClient.swift` (318)
- [-] `AIEngine.swift` (588)
- [-] `AIPage.swift` (371)
- [-] `AISignIn.swift` (99)
- [-] `AgentBanner.swift` (364)
- [-] `AgentControl.swift` (1,536)
- [-] `AgentTrust.swift` (465)

## B15 Mac-only: replace or drop — 18 files, 13,989 lines

- [-] `ApplePasswords.swift` (654)
- [-] `ApplePasswordsOffer.swift` (114)
- [-] `ApplePasswordsProtocol.swift` (673)
- [-] `ApplePasswordsSettings.swift` (189)
- [-] `Bench.swift` (7,428)
- [-] `BenchSeams.swift` (91)
- [-] `DevToolsPackages.swift` (916)
- [-] `Handoff.swift` (82)
- [-] `ICloudStandIn.swift` (78)
- [-] `ICloudSync.swift` (1,387)
- [-] `IPhoneAsk.swift` (235)
- [-] `SafariApps.swift` (163)
- [-] `Scripting.swift` (102)
- [-] `Sync.swift` (467)
- [-] `SyncDefault.swift` (60)
- [-] `SyncMerge.swift` (497)
- [-] `UpdateNotice.swift` (224)
- [-] `Updater.swift` (629)

**Ported: 141 of 220 files; dropped (no Linux counterpart, see DROPPED.md): 47.**

**Total: 220 files, 128,265 lines.** DevTools packages (Sources/DevTools*, ~73k lines) are not ported: Linux uses WebKitGTK's own Web Inspector.
