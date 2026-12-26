# HM Player

**An unofficial iPhone app that plays your own PC copy of *Hotline Miami* (2012) with a game controller.**
It is built on [OpenGMK](https://github.com/OpenGMK/OpenGMK), an open source rewrite of the GameMaker runner.

> **No game files and no game code are included, and none will be provided.** You need your own Steam copy of the
> game.
>
> HM Player is a free, non-commercial fan project. It isn't made, endorsed or supported by Dennaton Games or Devolver
> Digital. *Hotline Miami* is their trademark, used here only to say which game this works with. If you like the game,
> [buy it from them](https://store.steampowered.com/app/219150/Hotline_Miami/). Please don't sell this app or ask for
> donations for it.

## Versions

| Version | Download | Tried on an iPhone |
|---|---|---|
| 0.1 | [Releases](https://github.com/aadesousa/hm-player-ios/releases), pre-release | Yes: the tutorial and the first level |
| 0.2 | [Releases](https://github.com/aadesousa/hm-player-ios/releases), pre-release | No |
| 0.3 | **None yet.** It is the source code in this repository. Build it yourself, see [Building it yourself](#building-it-yourself) | No |

This page describes version 0.3. Where 0.1 or 0.2 differ, it says so. If a newer version gives you trouble, 0.1 is
the one that has been played on a phone.

## What you need

| | |
|---|---|
| The game | *Hotline Miami* from Steam, the Windows version. *Hotline Miami 2* doesn't work |
| An iPhone | iOS 17 or later |
| A game controller | **Required. There are no touch controls.** Any controller that works with iPhone should do, such as a Backbone One, Xbox or PlayStation controller. Only a Backbone One has been tried |
| A way to sideload apps | [SideStore](https://sidestore.io), [AltStore](https://altstore.io) or similar. The IPA is unsigned |
| A computer | To get the game files from Steam and copy them to the phone |
| A Mac with Xcode | Only if you build the app yourself |

## Installing

1. Download `HM-Player.ipa` from [Releases](https://github.com/aadesousa/hm-player-ios/releases) (0.1 or 0.2), or
   build 0.3 yourself.
2. Install it with your sideloading app. The IPA is unsigned, so that app signs it with your Apple ID. With a free Apple
   ID it stops opening after 7 days until you refresh it.
3. Open HM Player once, so that its folder appears.
4. On your computer, in Steam, right-click *Hotline Miami* and choose **Manage > Browse local files**.
5. Copy the whole `hotline_miami` folder into HM Player's folder. See the next section.
6. Connect your controller and open HM Player. It shows **Play** when it has found the game. If it shows
   **Check again**, the game was not found: finish copying and choose it.

To update, install the new version over the old one. Don't delete the app first: that deletes the game files and
your saves.

## Where the game files go

Into HM Player's own folder on the phone:

| What | Place |
|---|---|
| The game | *On My iPhone > HM Player >* `hotline_miami`, the whole folder as Steam has it |
| The file the app looks for | `HotlineMiami_Original.exe`, in HM Player's folder or up to two folders below it |
| The log | *On My iPhone > HM Player >* `hm-player.log`, and `hm-player.log.old` from the run before |

Ways to copy the folder:

- **Finder on a Mac, or iTunes / Apple Devices on Windows:** connect the phone, open it, then **Files** (File
  Sharing), and drag the folder onto HM Player.
- **The Files app on the phone:** *On My iPhone > HM Player*.

## Controls

The game's own Xbox controller layout is used. To see it, open **Options > Controls** in the game.

| | |
|---|---|
| Pause | The Back button (View on Xbox, the small button on the left). It isn't Start |
| Restart after dying | The button the game shows on screen |
| D-pad | Moves like the left stick |

HM Player's first screen:

| | |
|---|---|
| Up and down | Choose a row. In 0.3 with the d-pad or the left stick; in 0.1 and 0.2 with the d-pad |
| A | Press **Play**, or flip the chosen switch |
| Left and right | Flip the chosen switch |
| Start | **Play** |
| **Skip intro videos** (0.2 and later) | On by default. With it on, the two logos before the game's menu are not shown. The game itself only shows them on its first start |
| **Vibration** | The phone vibrates in place of the controller. On by default |

You can also tap the button and the switches on this first screen. Nothing else takes touch.

## What was tested, and what was not

**On a real iPhone:** one phone, an iPhone with the A19 Pro chip and a Backbone One controller. The tutorial and the
first level were played with version 0.1. That build had the same engine code and the app's earlier name.

**On Linux, with the same engine code and a scripted controller:**

- A new game, through the tutorial and the whole first chapter, to the score screen
- The first shop, the second chapter's apartment and into its level, reached by skipping ahead
- Dying and restarting, the pause menu, the options, and Continue after closing the game
- 19 minutes of play across 17 levels without a crash
- The game's two logos with and without its `skip` file, which is what the *Skip intro videos* switch makes or removes
- The first screen's menu logic (`ios/start_menu.h`) has its own test, `ios/start_menu_test.cpp`

**Not tested:**

- Finishing the second chapter, or anything after it
- Other iPhones, iPads and controllers
- **Everything new in 0.2 and 0.3 has not been tried on an iPhone.** That is: the controller is read on every frame,
  on the first screen too (0.3), where the left stick now works as well as the d-pad; everything is released when
  you leave the app; a trigger that reports itself held is corrected; the *Skip intro videos* switch. This code
  was compiled for iPhone without warnings, and no more than that

## Known problems

- **D-pad in menus.** On the one controller tried, the d-pad only registered "up" in menus. The same happened in an
  official iOS game with that controller, so the cause is the controller or iOS, not this app. The left stick works
  in menus. Version 0.3 writes every d-pad change to the log, to tell the two apart.
- If you go back to an earlier floor, die there, restart and return, that floor can lose its tiles and blood. You can
  keep playing.
- Steam achievements and leaderboards are left out.
- With a free Apple ID the app has to be refreshed every 7 days.

## Reporting a problem

Open an [issue](https://github.com/aadesousa/hm-player-ios/issues). Say which version of HM Player, your iPhone
model, iOS version and controller, and what you were doing. Attach `hm-player.log` from the app's folder.
**Never post game files or ask for them.**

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

This makes `out/hm-unsigned.ipa`, an unsigned IPA of version 0.3. Install it as in [Installing](#installing). The
script adds Rust's `aarch64-apple-ios` target itself. Versions 0.2 and 0.3 were built with it on a Mac; 0.2 took about
3 minutes.

The app can also be built with this repository's GitHub Actions workflow (`.github/workflows/ios.yml`, started by
hand), which is how 0.1 was built.

To run the first screen's test, on any computer with a C++20 compiler:

    cd ios
    c++ -std=c++20 start_menu_test.cpp && ./a.out

The IPA of version 0.1 was built from the same code just before the app was renamed. Its name, app ID and the matching
texts were then changed in the finished file, to match this source.

## Licence and credits

[GPL version 2](LICENSE), like OpenGMK. Each release's source is the tagged commit. Libraries under `engine/vendor` keep
their own licences.

- [OpenGMK](https://github.com/OpenGMK/OpenGMK) and its contributors
- [Klisee](https://github.com/Klisee) for Reloaded OpenGMK
- Dennaton Games, who made *Hotline Miami*

Most of the changes for this port were written with Claude Code.
