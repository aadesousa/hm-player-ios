# HM Player

**An unofficial iPhone app that plays your own PC copy of *Hotline Miami* (2012) with a game controller.**

> **No game files are included, and none will be provided.** You need your own Steam copy of the game.
>
> HM Player is a free, non-commercial fan project. It isn't made, endorsed or supported by Dennaton Games or Devolver
> Digital. *Hotline Miami* is their trademark, used here only to say which game this works with. If you like the game,
> [buy it from them](https://store.steampowered.com/app/219150/Hotline_Miami/). Please don't sell this app or ask for
> donations for it.

**[Download the latest version](https://github.com/aadesousa/hm-player-ios/releases)**

## What you need

- An iPhone with iOS 17 or later
- A game controller that works with iPhone, such as a Backbone One, Xbox or PlayStation controller.
  **There are no touch controls.** Only a Backbone One has been tried so far.
- *Hotline Miami* from Steam, for Windows. *Hotline Miami 2* doesn't work.
- A way to sideload apps, such as [SideStore](https://sidestore.io) or [AltStore](https://altstore.io)
- A computer, to get the game files from Steam

## Installing

1. Download `HM-Player.ipa` from [Releases](https://github.com/aadesousa/hm-player-ios/releases).
2. Install it with your sideloading app. The IPA is unsigned, so that app signs it with your Apple ID. With a free Apple
   ID it stops opening after 7 days until you refresh it. Your saves stay as long as you don't delete the app.
3. Open HM Player once, so that its folder appears.
4. On your computer, in Steam, right-click *Hotline Miami* and choose **Manage > Browse local files**.
5. Copy the whole `hotline_miami` folder, with `HotlineMiami_Original.exe` in it, into HM Player's folder. Use iTunes or
   Finder (**File Sharing**), or the Files app (**On My iPhone > HM Player**).
6. Connect your controller, open HM Player and press **Play**.

## Controls

The game's own Xbox controller layout is used. To see it, open **Options > Controls** in the game.

- **Pause:** the Back button (View on Xbox, the small button on the left). It isn't Start.
- **Restart after dying:** the button the game shows on screen
- **Vibration:** the phone vibrates in place of the controller. You can turn it off on HM Player's first screen.
- **Skip intro videos:** a switch on HM Player's first screen, on by default. With it on, the two logos before the
  game's menu are not shown. The game itself only shows them on its first start.

## What works

**On an iPhone:** the tutorial and the first level have been played with a Backbone One, on a build with the same engine
code and the app's earlier name.

**On Linux, with the same engine code and a scripted controller:**

- A new game, through the tutorial and the whole first chapter, to the score screen
- The first shop, the second chapter's apartment and into its level, reached by skipping ahead
- Dying and restarting, the pause menu, the options, and Continue after closing the game
- 19 minutes of play across 17 levels without a crash

**Not tested:** finishing the second chapter or anything after it. Other iPhones, iPads and controllers. What is new in
versions 0.2 and 0.3 (the controller is read on every frame, on the start screen too, where the left stick now works
as well as the d-pad; a trigger that reports itself held is corrected; the *Skip intro videos* switch) has not been
tried on an iPhone yet.

**Known problem:** if you go back to an earlier floor, die there, restart and return, that floor can lose its tiles and
blood. You can keep playing.

**Left out:** Steam achievements and leaderboards.

## If something goes wrong

Look at `hm-player.log` in the app's folder. You can attach it to an
[issue](https://github.com/aadesousa/hm-player-ios/issues), with your iPhone model, iOS version and controller, and what
you were doing. **Never post game files or ask for them.**

## How it works

*Hotline Miami* was made with GameMaker 7. HM Player contains a modified [OpenGMK](https://github.com/OpenGMK/OpenGMK),
an open source rewrite of the GameMaker runner, based on Klisee's
[Reloaded OpenGMK](https://github.com/Klisee/Reloaded-OpenGMK). It reads your copy of the game and runs it. It isn't an
emulator of Windows, and no code or artwork from the game is in this repository or the app. The icon was drawn for this
project.

Changes made to Reloaded OpenGMK in December 2026: GameMaker 7 support, missing functions, clearer error handling,
rendering fixes, replacements for the game's music, controller and Steam libraries, and the iOS app (OpenGL ES, audio,
controllers, phone vibration).

The engine still contains code for *Pokemon Reloaded*, the game that fork was made for, including its online mode. It is
turned off for other games.

## Building it yourself

You need a Mac with Xcode and [Rust](https://rustup.rs).

    git clone https://github.com/aadesousa/hm-player-ios
    cd hm-player-ios
    ios/build.sh

This makes `out/hm-unsigned.ipa`. The app can also be built with this repository's GitHub Actions workflow.

The IPA of version 0.1 was built from the same code just before the app was renamed. Its name, app ID and the matching
texts were then changed in the finished file, to match this source.

## Licence and credits

[GPL version 2](LICENSE), like OpenGMK. Each release's source is the tagged commit. Libraries under `engine/vendor` keep
their own licences.

- [OpenGMK](https://github.com/OpenGMK/OpenGMK) and its contributors
- [Klisee](https://github.com/Klisee) for Reloaded OpenGMK
- Dennaton Games, who made *Hotline Miami*

Most of the changes for this port were written with Claude Code.
