# Rust Mod Studio

Rust Mod Studio builds and packages mods for Command & Conquer: Red Alert 3. It runs [BinaryAssetBuilder Red Alert 3](https://github.com/rxzz0/BinaryAssetBuilder-Red-Alert-3) as a separate executable.

## Install

1. On 64-bit Windows with Red Alert 3 and its Mod SDK installed, download `RustModStudioSetup.exe` from the [latest release](https://github.com/rxzz0/RustModStudio/releases/latest).
2. Run setup. If setup cannot find the SDK, choose the root folder containing `Mods` and `Tools`.
3. Open `RustModStudio.exe` from the SDK root.

Setup installs Studio in the SDK root, `BinaryAssetBuilderRA3.exe` in `Tools`, and reference placeholders in `Art`. It replaces matching installed files. The original EA Mod Studio can still run alongside it.

For manual installation, download [RustModStudio.exe](https://github.com/rxzz0/RustModStudio/releases/tag/studio-v1.0.0), [the compiler](https://github.com/rxzz0/BinaryAssetBuilder-Red-Alert-3/releases/latest), and optionally [the Art placeholders](https://github.com/rxzz0/BinaryAssetBuilder-Red-Alert-3/releases/tag/art-placeholders) if your SDK needs them. Put Studio in the SDK root and the compiler in `Tools`. Extract `Art.zip` into the SDK root so its `Art` folder merges with the SDK's.

## Build a mod

1. Select the mod and enable the build stages you need. Studio can compile AptUI, global and static data, build maps, merge precompiled assets, and fix linked assets.
2. Enable **Create BIG Files** and **Create Skudef Files** to package the mod for the game. Click **Build**.
3. Check **Build Log** for progress and the final output paths. The usual destination is `Documents\Red Alert 3\Mods\[ModName]`.

To include existing archives, create a `Bigs` folder inside your mod, such as `Mods/MyMod/Bigs`. Put your `.big` files in it and enable **Include BIG Files**. Studio copies them as named. Enable **Create Skudef Files** to load the copied archives in game.

**Build Log** shows live progress. **Error Log** groups diagnostics. Use **Log History** to search and export saved logs. **Settings** includes Default and Red Alert 3 styles, Light and Dark modes, font size, map folders, and a release checker.

In Settings, **Check for Updates** checks the latest Studio installer and compiler versions. **Update** verifies the standalone downloads, replaces the newer executables, and reopens Studio. If you installed the first 1.0 package before these downloads were split, rerun the current installer or replace Studio with the standalone EXE once to get the updated updater.

## Work in progress

Map building is still in development. **Build Maps** is available, and byte-for-byte compatibility with EA's compiler still needs work for some maps. Set custom source directories under **Settings → Map Folders**. Include the failing step and relevant log lines when reporting a problem.

## Command line

```powershell
& .\RustModStudio.exe --version | Out-Host
& .\RustModStudio.exe --build-mod MyMod --version 1.00 | Out-Host
```

## Build from source

Run `cargo build --locked --release` from this repository with Rust stable and the Visual Studio C++ Build Tools. The release executable is `target/release/RustModStudio.exe`.

Studio supports custom artwork in the `theme` folder beside the executable. To use your own wallpaper, save it as `theme/red-alert-3/wallpaper.png`. For a custom build, `RUST_MOD_STUDIO_THEME_DIR` can bundle local control art and `RUST_MOD_STUDIO_WALLPAPER` can bundle a PNG wallpaper.

The Red Alert 3 header emblem, window icon, and Windows file icon are embedded in the Studio executable by default.

## Credits and license

- Engineering — Rxzz0
- Design — Rxzz0, Gamezerve, and Mavtor
- Testing — Rxzz0, Gamezerve, Mavtor, Chrishabis, and Master Purple

Thanks to Bibber for the original SDK Expansion. The code is licensed under the [MIT License](https://github.com/rxzz0/RustModStudio/blob/main/LICENSE).
