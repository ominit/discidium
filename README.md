# Discidium

Discidium is a plugin-first Discord client written in Rust.

It aims to do everything the official client does, with every feature as a plugin you can turn off or replace.

## Motivation

I've been using modded Discord clients since around 2019. I started with [BetterDiscord](https://github.com/BetterDiscord/BetterDiscord) and held out on it until September 2022, when a Discord update broke it and a lot of other client mods shut down. When [Vencord](https://github.com/Vendicated/Vencord) came out, I swapped to it and have used it ever since. On mobile, I used [Enmity](https://github.com/enmity-mod/enmity) on iOS at one point, and [Aliucord](https://github.com/Aliucord/Aliucord) on Android until I swapped to [Kettu](https://codeberg.org/cocobo1/Kettu). I've also kept up with the rest of the scene, like [shelter](https://github.com/uwu/shelter) from [uwu.network](https://uwu.network/).

I first had the idea for Discidium in 2024, but the Rust UI libraries back then burned me out. Each one was either missing features I needed or terrible to work with, so I stopped.

What got me back into it is Phoenix, Discord's new native client written in Rust. Mods like Vencord patch the JavaScript in Discord's Electron app. Once Phoenix fully replaces that app, there won't be any JavaScript to patch. Modding a compiled binary is possible, but it isn't practical. Anything beyond small changes takes a lot of work, and the next Discord update can break it. A custom client avoids that because it doesn't depend on Discord's app at all.

It's also a better time to build one. UI in Rust isn't solved, but it's much better than it was, and Discidium uses [Rune](https://github.com/anomalyco/rune) for it. AI is good enough now that, with the setup I have, agents can build most of Discidium on their own.

I want everything to be a plugin, even the default client. The core is a library that logs in, stays connected and sends requests to Discord. Everything you see and click on is a plugin that uses the library, so if you don't like how the default client does something, you can swap that part for your own.

Only the plugins that recreate the official client will be on by default. The rest stay off until you turn them on.

---

Below is LLM generated

## Status

Discidium is early, and you will run into bugs. It runs on Windows, macOS and x86_64 Linux.

You can write your own plugins in [Gleam](https://gleam.run). The Plugins page in the settings opens the folder they go in, and you don't need to install Gleam. They can add to messages and the message bar, change what you send, and use the websites they list. There are [three examples](crates/discidium-outside/samples) to start from. Installing a plugin from a link isn't built yet, and the default client is still compiled in instead of being a set of plugins.

What works:

- Servers, channels, threads, forums, direct messages and group chats
- Managing a server's channels, roles and settings
- Replies, edits, reactions, forwarding, pins, search, attachments, and creating and voting in polls
- GIFs, stickers, custom emoji and slash commands
- Spellcheck and on-demand message translation with Google Translate
- Friends, profiles, connected accounts, statuses and member lists
- Showing the game you're playing
- Music that Discord reports as your listening activity appears above your account. Turn off **Show now playing** in Settings > Activity to hide it.
- Custom keyboard shortcuts and back and forward navigation
- Multiple accounts, including bots. In Switch accounts, click a name to switch or the arrow beside it to open a separate window.
- Copying images and magnifying details. Hold the mouse button over an image in the viewer to zoom in, then release to return.

### Calls and screen sharing

You can join voice channels, call friends and groups, share your camera or screen, and watch other people's streams. Calls use end-to-end encryption.

Turn on **Push to talk** in Settings > Voice to choose a shortcut. If your desktop doesn't support global shortcuts, you can hold the button in the call panel instead.

When you share your screen, choose **Apps** to share only the apps you select, or **Desktop** to share everything except the apps you mute. Both modes leave out Discidium's calls and notifications. Turn on Discidium in the list to share audio files and voice messages you play.

On Windows and Linux, **Device** shares everything playing through one audio output, even when you share just one window. Use a different output for the call to avoid echo.

## Before you log in

Third-party clients break Discord's terms of service, and Discord can ban accounts that use them. By default, Discidium tries to send the same requests as Discord's web client, and it follows Discord's rate limits. That doesn't make it safe. Don't log in with an account you'd mind losing.

Discidium keeps your login in the system keychain. On Linux that means a Secret Service provider such as GNOME Keyring or KWallet. Without one, you have to log in every time you open it.

Discidium also saves recent messages and images on disk so you can read cached channels and DMs offline. If you try to send a message while offline, it stays in the message box until you send it yourself.

## Install

Download it from the [latest release](https://github.com/ominit/discidium/releases/latest). It downloads its own updates and installs them when you restart or close it.

- Windows: run `discidium-windows-x86_64-setup.exe`. It isn't signed by a known publisher, so Windows warns you. Click "More info", then "Run anyway".
- macOS 13 or newer: open the `.dmg` for your Mac, `aarch64` for Apple Silicon or `x86_64` for Intel, and drag Discidium to Applications. macOS blocks it the first time. Allow it in System Settings, under Privacy & Security.
- Linux: make `discidium-linux-x86_64.AppImage` executable and run it. It needs Ubuntu 22.04, Debian 12 or something newer.

## Run it with Nix

The Nix version doesn't update itself. It builds from source and needs a few of Nix's experimental features. On NixOS, add them to your configuration and rebuild:

```nix
nix.settings.experimental-features = [
  "nix-command"
  "flakes"
  "ca-derivations"
  "dynamic-derivations"
  "recursive-nix"
];
```

To look around without an account, open the demo. It has made-up servers and messages, and it doesn't contact Discord.

```sh
nix run github:ominit/discidium -- --replay demo
```

To log in with your own account:

```sh
nix run github:ominit/discidium
```

The first run compiles everything, so it takes a while.

## License

Discidium is licensed under [Apache-2.0](LICENSE). The [emoji](crates/discidium/assets/emoji/LICENSE) and [icons](crates/discidium/src/icons/LICENSE) come from other projects and keep their own licenses.
