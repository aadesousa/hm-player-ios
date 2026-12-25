# Hotline Miami on iPhone (unofficial)

An unofficial, non-commercial app shell and engine that plays **your own copy** of the PC version of *Hotline Miami*
(2012) on an iPhone, with a game controller.

**No game files are included, and none will be provided.** You need the Steam version of the game. This project isn't
made, endorsed or supported by Dennaton Games or Devolver Digital. *Hotline Miami* is their trademark, used here only to
say which game this works with. If you like the game, buy it from them.

## How it works

The original game was made with GameMaker 7. This is a modified [OpenGMK](https://github.com/OpenGMK/OpenGMK), an open
source rewrite of the GameMaker runner, based on Klisee's
[Reloaded OpenGMK](https://github.com/Klisee/Reloaded-OpenGMK). It reads your copy of the game and runs it. No code or
artwork from the game is in this repository.

Main changes: GameMaker 7 support, missing functions, replacements for the game's music and controller libraries, and the
iOS app (OpenGL ES, audio, controllers, phone vibration).

## What you need

- An iPhone with iOS 17 or later
- A controller. **There are no touch controls.**
- The Steam version of the game. Copy the whole `hotline_miami` folder, with `HotlineMiami_Original.exe` in it, into the
  app's folder with the Files app, or with file sharing in iTunes or Finder.
- A Mac with Xcode and Rust, to build the app

## Building

    ios/build.sh

This makes `out/hm-unsigned.ipa`, which you sign and install with your own Apple ID, for example with SideStore.

## State

Early. On an iPhone, the tutorial and the first level have been played. On Linux, with the same engine code, a scripted
controller played from a new game to the first score screen, and separately from the first shop into the Chapter 2 level.
Dying, restarting, the pause menu, the options and Continue were tried there too. Later chapters are untested.

If something breaks, `hotline-miami.log` in the app's folder says what happened. Please don't post game files in issues.

## Licence and credits

GPL version 2, like OpenGMK: see [LICENSE](LICENSE). Libraries under `engine/vendor` keep their own licences.

- [OpenGMK](https://github.com/OpenGMK/OpenGMK) and its contributors
- [Klisee](https://github.com/Klisee) for Reloaded OpenGMK

Most of the changes for this port were written with Claude Code.
