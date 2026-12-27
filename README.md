# Image Ferry

An open-source, offline image converter for Linux. Built in Rust and Tauri 2,
with Flatpak as the intended installation method for immutable Linux desktops.

## What it does

1. Open a PNG, JPEG, WebP, BMP, TIFF, or static GIF using **Choose an image**.
2. Pick **PNG**, **JPEG**, **WebP**, **BMP**, or **TIFF**. JPEG lets you choose the quality; WebP uses lossless encoding.
3. Click **Convert and save…**, then choose where to save the new image.

The app converts one file at a time. GIF is input-only. Animated PNG, WebP,
and GIF and multi-page TIFF files are rejected.
JPEG replaces transparency with white. Output does not preserve original
metadata or embedded color profiles. Input is limited to 64 MiB, 32 megapixels,
and 12,000 pixels on either side. If drag-and-drop cannot open a file inside
Flatpak, use the file picker to grant access to that file.

## Get an installer without writing code

This project ships source code and an automated build, not a published Flathub listing.

1. Put the project in a GitHub repository. Include hidden files such as
   `.github/workflows/linux.yml`; without that folder, the build won't appear.
2. Open your repository's **Actions** tab and select **Linux build**. A push
   should have started a run. You can also choose **Run workflow** after the
   workflow exists on your default branch.
3. After a successful run, download **Image-Ferry-Linux-x86_64** from the run's
   **Artifacts** section and extract the ZIP. The installer inside is
   `app.imageferry.ImageFerry.flatpak`. This workflow targets x86-64 PCs.
4. Open the `.flatpak` file with your distro's software center if it supports
   local bundles, or open a terminal in the extracted folder and paste:

   ```sh
   flatpak remote-add --user --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
   flatpak install --user ./app.imageferry.ImageFerry.flatpak
   ```

5. Launch **Image Ferry** from the application menu.

Before sharing a first bundle, install it on your distro and test choosing
and saving files in your Downloads folder on both Wayland and X11 if available.
The Flatpak does not request host filesystem or network access. It relies on
the desktop file picker to grant access to the files you select.

## For contributors

- `converter/`: Rust conversion library and tests, with no GUI dependencies.
- `src-tauri/`: Tauri commands and permissions. Linux needs GTK 3 development
  files, WebKitGTK 4.1, D-Bus development files and pkg-config to build it natively.
- `ui/`: HTML, CSS, and JavaScript; no npm build step.
- `packaging/`: Flatpak desktop metadata and a generator for pinned crate downloads.

Run from the project root:

```sh
cargo test --locked -p image-ferry-core
node --test tests/ui.test.cjs
# Preview the native app once Tauri's Linux development dependencies are installed:
npx --yes @tauri-apps/cli@2 dev
```

To build a Flatpak locally with Flatpak Builder, Python 3.11+, and Flathub configured:

```sh
python3 packaging/cargo-sources.py
flatpak-builder --user --install-deps-from=flathub --default-branch=stable --force-clean --repo=flatpak-repo flatpak-build app.imageferry.ImageFerry.json
flatpak build-bundle --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo flatpak-repo app.imageferry.ImageFerry.flatpak app.imageferry.ImageFerry stable
```

Licensed under the [MIT License](LICENSE).
