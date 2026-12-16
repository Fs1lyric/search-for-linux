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
- [x] `Twins.swift` (485)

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
- [x] `ClientCertificates.swift` (322)
- [x] `Notifications.swift` (503)
- [x] `PointerLock.swift` (213)
- [x] `Privacy.swift` (157)
- [x] `Proxy.swift` (395)
- [x] `RecordingIndicator.swift` (249)
- [x] `Shield.swift` (280)
- [x] `SiteCard.swift` (987)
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
- [x] `ExtensionCapture.swift` (498)
- [x] `ExtensionExternal.swift` (128)
- [x] `ExtensionFetch.swift` (953)
- [x] `ExtensionFiles.swift` (42)
- [x] `ExtensionNative.swift` (460)
- [x] `ExtensionOffscreen.swift` (285)
- [x] `ExtensionPageScript.swift` (271)
- [x] `ExtensionPopup.swift` (541)
- [x] `ExtensionRedirectPolicy.swift` (127)
- [x] `ExtensionReturnNavigation.swift` (106)
- [x] `ExtensionSandbox.swift` (123)
- [x] `ExtensionShims.swift` (7,434)
- [x] `ExtensionSiteAccess.swift` (336)
- [x] `ExtensionSocket.swift` (187)
- [x] `ExtensionWatch.swift` (313)
- [x] `ExtensionWorkerRecovery.swift` (197)
- [x] `Extensions.swift` (2,950)
- [x] `ExtensionsUI.swift` (545)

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

## Catch-up to 1.0.29 (upstream `6d531e9` to `408f6139`)

Plan and rules: CATCHUP.md. Tick a file when its upstream change is in the Rust module and that change's
upstream tests are ported too. 78 new files, 133 changed ported files; changes to dropped files are
skipped. Numbers are lines for new files and lines added + removed for changed ones.

### C1 Extensions

New:

- [ ] `ExtensionProxy.swift` (726)
- [ ] `ExtensionDevtools.swift` (635)
- [ ] `ExtensionOptionalGrants.swift` (146)

Changed:

- [ ] `ExtensionShims.swift` (1,592)
- [ ] `Extensions.swift` (1,060)
- [ ] `ExtensionNative.swift` (420)
- [ ] `ExtensionsUI.swift` (150)

### C2 Blocking

New:

- [ ] `CustomFilters.swift` (428)
- [ ] `FilterRules.swift` (296)
- [ ] `FilterResponses.swift` (268)
- [ ] `AdWalls.swift` (161)
- [ ] `ShieldSettings.swift` (119)
- [ ] `YouTubePiPSkip.swift` (90)
- [ ] `PopUnders.swift` (49)
- [ ] `SoundCloudAds.swift` (47)

Changed:

- [ ] `YouTubeAds.swift` (613)
- [ ] `Shield.swift` (170)

### C3 Sign-ins and passwords

New:

- [ ] `SessionCookies.swift` (778)
- [ ] `SharedSignIns.swift` (677)
- [ ] `SharedSignInsSettings.swift` (477)
- [ ] `TypedPassword.swift` (161)
- [ ] `HTTPAuthentication.swift` (100)
- [ ] `SecureInput.swift` (93)
- [ ] `TrustAnswers.swift` (90)
- [ ] `MessageCodeTarget.swift` (33)

Changed:

- [ ] `Forms.swift` (773)
- [ ] `Vault.swift` (156)

### C4 Browser.swift alone

Changed:

- [ ] `Browser.swift` (4,328)

### C5 Tabs and pages

New:

- [ ] `CaptivePortal.swift` (398)
- [ ] `ScrollFrames.swift` (324)
- [ ] `TidyTitles.swift` (253)
- [ ] `DNSRetry.swift` (234)
- [ ] `InternationalDomain.swift` (177)
- [ ] `LoadTurns.swift` (137)
- [ ] `ScrollKept.swift` (128)
- [ ] `StayBehind.swift` (115)
- [ ] `SiteDataReload.swift` (66)
- [ ] `TabMemory.swift` (61)
- [ ] `CaptivePortalBar.swift` (48)
- [ ] `TabJumps.swift` (36)
- [ ] `WebProcess.swift` (31)

Changed:

- [ ] `Tab.swift` (2,266)
- [ ] `Sleep.swift` (320)
- [ ] `TabDrag.swift` (271)
- [ ] `TabSwitcher.swift` (154)

### C6 The column, tab bar and split

New:

- [ ] `FolderPeek.swift` (295)
- [ ] `IconBackdrop.swift` (266)
- [ ] `Toolbar.swift` (167)
- [ ] `ColumnCarry.swift` (136)
- [ ] `RowPlacement.swift` (120)
- [ ] `MergeHint.swift` (85)
- [ ] `SplitControls.swift` (83)
- [ ] `ImageBackdrop.swift` (24)

Changed:

- [ ] `Side.swift` (2,129)
- [ ] `TabBar.swift` (1,054)
- [ ] `SideIcons.swift` (503)
- [ ] `Split.swift` (381)
- [ ] `SplitView.swift` (268)
- [ ] `SplitTabItem.swift` (188)

### C7 Spaces

New:

- [ ] `SpacesSpread.swift` (1,339)
- [ ] `WashMix.swift` (197)
- [ ] `SpaceWheel.swift` (183)
- [ ] `PeekBeyond.swift` (159)
- [ ] `SpaceSettings.swift` (138)

Changed:

- [ ] `Spaces.swift` (1,333)
- [ ] `SpaceSwipe.swift` (673)

### C8 Settings

New:

- [ ] `SettingsTransfer.swift` (171)

Changed:

- [ ] `Prefs.swift` (1,188)
- [ ] `SettingsIndex.swift` (1,111)
- [ ] `Settings.swift` (884)
- [ ] `WhatsNew.swift` (721)

### C9 Home and new pages

New:

- [ ] `HomeTiles.swift` (974)
- [ ] `Cards.swift` (935)
- [ ] `UserScripts.swift` (606)
- [ ] `LocalMarkdownPreview.swift` (348)
- [ ] `MarkdownDocument.swift` (295)
- [ ] `MarkdownProbe.swift` (269)
- [ ] `DataPages.swift` (267)
- [ ] `CardsUI.swift` (265)
- [ ] `LocalMarkdownView.swift` (235)
- [ ] `HistoryExport.swift` (160)
- [ ] `AppSites.swift` (142)
- [ ] `PullRequestStatus.swift` (128)
- [ ] `RemoteMarkdown.swift` (62)
- [ ] `BookmarksExport.swift` (59)
- [ ] `Octicons.swift` (22)

Changed:

- [ ] `Markdown.swift` (190)

Removed upstream (delete the Rust module):

- [ ] `HomeStickers.swift`
- [ ] `HomeWalls.swift`

### C10 Windows and the long tail

New:

- [ ] `DownloadFlight.swift` (232)
- [ ] `GoToSelection.swift` (198)
- [ ] `FindIndicator.swift` (121)
- [ ] `CaptureSign.swift` (111)
- [ ] `ModernKeys.swift` (104)
- [ ] `WindowCorners.swift` (98)
- [ ] `PDFUnclip.swift` (67)
- [ ] `Relaunch.swift` (58)
- [ ] `CompositionReturn.swift` (38)
- [ ] `FrameZoom.swift` (38)
- [ ] `WheelZoom.swift` (38)
- [ ] `MenuImages.swift` (25)

Changed:

- [ ] `App.swift` (829)
- [ ] `Windows.swift` (708)
- [ ] `Little.swift` (643)
- [ ] `Fold.swift` (550)
- [ ] `PaneStage.swift` (489)
- [ ] `Peek.swift` (469)
- [ ] `PageFind.swift` (452)
- [ ] `Float.swift` (449)
- [ ] `Stage.swift` (411)
- [ ] `Omnibox.swift` (384)
- [ ] `Store.swift` (382)
- [ ] `Fetching.swift` (374)
- [ ] `Bookmarks.swift` (344)
- [ ] `Design.swift` (334)
- [ ] `Glass.swift` (280)
- [ ] `Dialogs.swift` (276)
- [ ] `BookmarksBar.swift` (247)
- [ ] `Proxy.swift` (244)
- [ ] `Curtain.swift` (235)
- [ ] `OneWindow.swift` (225)
- [ ] `Recall.swift` (186)
- [ ] `Links.swift` (185)
- [ ] `AddressLine.swift` (178)
- [ ] `Shortcuts.swift` (169)
- [ ] `SiteCard.swift` (154)
- [ ] `WheelGlide.swift` (144)
- [ ] `Launcher.swift` (138)
- [ ] `ThemesPage.swift` (136)
- [ ] `Accounts.swift` (129)
- [ ] `Profiles.swift` (128)
- [ ] `PinFolderViews.swift` (118)
- [ ] `Twins.swift` (114)
- [ ] `History.swift` (112)
- [ ] `HomeTheme.swift` (104)
- [ ] `PinPreview.swift` (103)
- [ ] `Icons.swift` (96)
- [ ] `MediaKeys.swift` (94)
- [ ] `Player.swift` (91)
- [ ] `BrowserPinFolders.swift` (89)
- [ ] `Address.swift` (78)
- [ ] `PinFolders.swift` (78)
- [ ] `ExtensionFetch.swift` (76)
- [ ] `BookmarksFile.swift` (75)
- [ ] `PopupGesture.swift` (75)
- [ ] `MovePicked.swift` (74)
- [ ] `ExtensionExternal.swift` (73)
- [ ] `Loot.swift` (69)
- [ ] `Session.swift` (65)
- [ ] `Plate.swift` (59)
- [ ] `Lights.swift` (58)
- [ ] `AtRest.swift` (56)
- [ ] `ExtensionOffscreen.swift` (56)
- [ ] `ImageMenu.swift` (56)
- [ ] `Swipe.swift` (56)
- [ ] `Import.swift` (55)
- [ ] `SidePanel.swift` (54)
- [ ] `ExtensionPopup.swift` (52)
- [ ] `DownloadsFloat.swift` (50)
- [ ] `ShortcutsPage.swift` (49)
- [ ] `SpacesExport.swift` (49)
- [ ] `ExtensionPageScript.swift` (48)
- [ ] `AddressCommands.swift` (47)
- [ ] `ImportPanel.swift` (46)
- [ ] `Passwords.swift` (46)
- [ ] `ExtensionCapture.swift` (44)
- [ ] `ExtensionWorkerRecovery.swift` (43)
- [ ] `PageDrafts.swift` (43)
- [ ] `DuskColours.swift` (40)
- [ ] `WindowTitle.swift` (38)
- [ ] `AtRestLine.swift` (37)
- [ ] `PageQuestions.swift` (36)
- [ ] `ColumnMenu.swift` (34)
- [ ] `Dusk.swift` (32)
- [ ] `ExtensionSiteAccess.swift` (29)
- [ ] `Pins.swift` (27)
- [ ] `ExtensionSocket.swift` (25)
- [ ] `OptIn.swift` (25)
- [ ] `SpaceGradient.swift` (25)
- [ ] `Archive.swift` (24)
- [ ] `SiteSearch.swift` (24)
- [ ] `PinDrop.swift` (22)
- [ ] `TabGroups.swift` (21)
- [ ] `HomeGrid.swift` (20)
- [ ] `ImportZen.swift` (20)
- [ ] `ExtensionWatch.swift` (19)
- [ ] `Crx.swift` (18)
- [ ] `EngineSuggest.swift` (12)
- [ ] `Keyword.swift` (12)
- [ ] `Find.swift` (9)
- [ ] `StatusLine.swift` (8)
- [ ] `ImportFile.swift` (7)
- [ ] `LiveFolders.swift` (7)
- [ ] `StoreRelay.swift` (6)
- [ ] `InternalPages.swift` (5)
- [ ] `Webmail.swift` (5)
- [ ] `ImportSession.swift` (4)
- [ ] `Privacy.swift` (4)
- [ ] `Screenshots.swift` (4)
- [ ] `SpaceRoutes.swift` (4)
- [ ] `TabShortcutHint.swift` (4)
- [ ] `SiteStyles.swift` (3)
- [ ] `ClientCertificates.swift` (2)
- [ ] `ExtensionSandbox.swift` (2)
- [ ] `Notifications.swift` (2)
- [ ] `PinIconHome.swift` (2)
- [ ] `Reader.swift` (2)
- [ ] `ImportGeckoTabs.swift` (1)

### C11 Mac-only decisions and wrap-up

New:

- [ ] `AppleKeeper.swift` (727)
- [ ] `MeetPiP.swift` (687)
- [ ] `FullScreenLights.swift` (151)
- [ ] `FullScreenTransition.swift` (47)
- [ ] `FullScreenTitle.swift` (34)

