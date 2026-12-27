use image_ferry_core::{convert_file, Format};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum OutputFormat {
    Png,
    Jpeg,
    Webp,
    Bmp,
    Tiff,
}

#[tauri::command]
async fn convert_image(
    input: PathBuf,
    output: PathBuf,
    format: OutputFormat,
    quality: u8,
) -> Result<(), String> {
    let format = match format {
        OutputFormat::Png => Format::Png,
        OutputFormat::Jpeg => Format::Jpeg,
        OutputFormat::Webp => Format::Webp,
        OutputFormat::Bmp => Format::Bmp,
        OutputFormat::Tiff => Format::Tiff,
    };
    tauri::async_runtime::spawn_blocking(move || convert_file(&input, &output, format, quality))
        .await
        .map_err(|e| format!("The conversion stopped unexpectedly: {e}"))?
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![convert_image])
        .run(tauri::generate_context!())
        .expect("could not start Image Ferry");
}
