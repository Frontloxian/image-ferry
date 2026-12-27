"use strict";

const byId = (id) => document.getElementById(id);
const pick = byId("pick");
const save = byId("save");
const options = byId("options");
const status = byId("status");
const quality = byId("quality");
const bridge = window.__TAURI__;
const formats = {
  png: { label: "PNG", ext: "png", extensions: ["png"] },
  jpeg: { label: "JPEG", ext: "jpg", extensions: ["jpg", "jpeg", "jpe", "jfif"] },
  webp: { label: "WebP", ext: "webp", extensions: ["webp"] },
  bmp: { label: "BMP", ext: "bmp", extensions: ["bmp"] },
  tiff: { label: "TIFF", ext: "tiff", extensions: ["tif", "tiff"] },
};
const sourceExtensions = [...Object.values(formats).flatMap((item) => item.extensions), "gif"];
const nameOf = (path) => path.split("/").at(-1);
const extensionOf = (name) => name.includes(".") ? name.split(".").at(-1).toLowerCase() : "";
const selectedFormat = () => document.querySelector('input[name="format"]:checked').value;
let source = null;
let busy = false;

function message(text, kind = "info") {
  status.textContent = text;
  status.dataset.kind = kind;
}

function refresh() {
  pick.disabled = busy || !bridge;
  save.disabled = options.disabled = busy || !source || !bridge;
  byId("jpeg-options").hidden = selectedFormat() !== "jpeg";
  byId("quality-value").value = quality.value;
}

function selectSource(path) {
  source = path;
  const name = nameOf(path);
  byId("source-name").textContent = name;
  byId("source-detail").textContent = "Click to choose a different image";
  document.querySelector(`input[value="${extensionOf(name) === "webp" ? "png" : "webp"}"]`).checked = true;
  message("Choose an output format, then convert and save.");
  refresh();
}

pick.addEventListener("click", async () => {
  busy = true;
  refresh();
  try {
    const path = await bridge.core.invoke("plugin:dialog|open", {
      options: { multiple: false, directory: false, filters: [{ name: "Images", extensions: sourceExtensions }] },
    });
    if (path) selectSource(path);
  } catch (error) {
    message(`Could not choose a file: ${error}`, "error");
  } finally {
    busy = false;
    refresh();
  }
});

save.addEventListener("click", async () => {
  if (!source || busy) return;
  const format = selectedFormat();
  const { label, ext, extensions } = formats[format];
  const stem = nameOf(source).replace(/\.[^.]+$/, "") || "image";
  busy = true;
  refresh();
  try {
    const output = await bridge.core.invoke("plugin:dialog|save", {
      options: { defaultPath: `${stem}-converted.${ext}`, filters: [{ name: label, extensions }] },
    });
    if (!output) return;
    if (!extensions.includes(extensionOf(nameOf(output)))) {
      message(`Save the ${label} image with the .${ext} extension.`, "error");
      return;
    }
    message("Converting image…");
    await bridge.core.invoke("convert_image", { input: source, output, format, quality: Number(quality.value) });
    message(`Saved ${nameOf(output)}`, "success");
  } catch (error) {
    message(String(error), "error");
  } finally {
    busy = false;
    refresh();
  }
});

options.addEventListener("change", refresh);
quality.addEventListener("input", refresh);
refresh();

if (bridge) {
  bridge.window.getCurrentWindow().onDragDropEvent(({ payload }) => {
    const hovering = !busy && (payload.type === "enter" || payload.type === "over");
    pick.classList.toggle("dragging", hovering);
    if (busy || payload.type !== "drop") return;
    if (payload.paths.length !== 1) {
      message("Drop one image at a time.", "error");
      return;
    }
    selectSource(payload.paths[0]);
    message("Choose an output format. If a dropped file can’t be opened, choose it using the file picker.");
  }).catch(() => message("Drag and drop is unavailable. Use the file picker instead."));
} else {
  message("Open this interface in the Image Ferry desktop app to convert images.");
}
